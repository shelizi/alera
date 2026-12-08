//! Review a bounded ZIP snapshot and publish a fresh directory using the
//! existing native no-replace rename. Never merge into an existing tree.
use super::*;
use std::collections::BTreeMap;
use std::io::Cursor;
use zip::{CompressionMethod, ZipArchive};

pub const MAX_ZIP_SOURCE_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_ZIP_EXPANDED_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_ZIP_ENTRIES: usize = 1024;
const MAX_ZIP_PATH_BYTES: usize = 64 * 1024;
const MAX_ZIP_CENTRAL_BYTES: usize = 2 * 1024 * 1024;
const MAX_ZIP_DEPTH: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceZipEntry {
    pub relative_path: String,
    pub is_directory: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceZipInventory {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub expanded_bytes: u64,
    pub entries: Vec<WorkspaceZipEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceZipReview {
    pub inventory: WorkspaceZipInventory,
    pub destination: String,
    pub parent_identity: u64,
}

struct Node {
    entry: WorkspaceZipEntry,
    index: Option<usize>,
}

struct Snapshot {
    archive: ZipArchive<Cursor<Vec<u8>>>,
    inventory: WorkspaceZipInventory,
    nodes: BTreeMap<String, Node>,
}

fn zip_error(_: zip::result::ZipError) -> WorkspaceFileError {
    invalid("Invalid, encrypted, or unsupported ZIP")
}

fn supported() -> Result<(), WorkspaceFileError> {
    if cfg!(any(windows, target_os = "linux")) {
        Ok(())
    } else {
        Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "ZIP extraction is not supported on this Host",
        ))
    }
}

// Reject split, ZIP64 and oversized central directories before the decoder
// allocates its entry index. Only an ordinary single-disk ZIP32 is admitted.
fn preflight(bytes: &[u8]) -> Result<usize, WorkspaceFileError> {
    fn u16_at(b: &[u8], i: usize) -> usize {
        u16::from_le_bytes(b[i..i + 2].try_into().unwrap()) as usize
    }
    fn u32_at(b: &[u8], i: usize) -> usize {
        u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
    }
    if bytes.len() < 22 {
        return Err(invalid("Invalid ZIP end record"));
    }
    let end = (bytes.len().saturating_sub(65557)..=bytes.len() - 22)
        .rev()
        .find(|&i| {
            bytes[i..i + 4] == *b"PK\x05\x06" && i + 22 + u16_at(bytes, i + 20) == bytes.len()
        })
        .ok_or_else(|| invalid("Invalid ZIP end record"))?;
    let count = u16_at(bytes, end + 10);
    let length = u32_at(bytes, end + 12);
    let offset = u32_at(bytes, end + 16);
    if u16_at(bytes, end + 4) != 0
        || u16_at(bytes, end + 6) != 0
        || u16_at(bytes, end + 8) != count
        || count > MAX_ZIP_ENTRIES
        || length > MAX_ZIP_CENTRAL_BYTES
        || offset.checked_add(length) != Some(end)
    {
        return Err(invalid(
            "Unsupported ZIP32 central directory or entry limit",
        ));
    }
    let mut cursor = offset;
    for _ in 0..count {
        if end.saturating_sub(cursor) < 46
            || bytes[cursor..cursor + 4] != *b"PK\x01\x02"
            || u16_at(bytes, cursor + 34) != 0
            || [20, 24, 42]
                .iter()
                .any(|field| u32_at(bytes, cursor + field) == u32::MAX as usize)
        {
            return Err(invalid("Invalid ZIP central entry"));
        }
        let size = 46
            + u16_at(bytes, cursor + 28)
            + u16_at(bytes, cursor + 30)
            + u16_at(bytes, cursor + 32);
        cursor = cursor
            .checked_add(size)
            .filter(|&n| n <= end)
            .ok_or_else(|| invalid("Invalid ZIP central entry length"))?;
    }
    if cursor != end {
        return Err(invalid("ZIP central directory count differs"));
    }
    Ok(count)
}

fn add_node(
    nodes: &mut BTreeMap<String, Node>,
    path: &str,
    directory: bool,
    size: u64,
    index: Option<usize>,
    paths: &mut usize,
) -> Result<(), WorkspaceFileError> {
    let key = path.to_lowercase();
    if let Some(existing) = nodes.get_mut(&key) {
        if existing.entry.relative_path != path
            || !directory
            || !existing.entry.is_directory
            || (index.is_some() && existing.index.is_some())
        {
            return Err(invalid("ZIP contains duplicate or conflicting paths"));
        }
        if index.is_some() {
            existing.index = index;
        }
        return Ok(());
    }
    *paths += path.len();
    if nodes.len() >= MAX_ZIP_ENTRIES || *paths > MAX_ZIP_PATH_BYTES {
        return Err(invalid(
            "ZIP inventory exceeds supported entry or path budget",
        ));
    }
    nodes.insert(
        key,
        Node {
            entry: WorkspaceZipEntry {
                relative_path: path.into(),
                is_directory: directory,
                size_bytes: size,
            },
            index,
        },
    );
    Ok(())
}

fn load(
    root: &WorkspaceFileRoot,
    path: &str,
    expected_size: u64,
) -> Result<Snapshot, WorkspaceFileError> {
    supported()?;
    let (directory, name) = source_parts(path)?;
    if !name.to_ascii_lowercase().ends_with(".zip")
        || expected_size > MAX_ZIP_SOURCE_BYTES
        || expected_size < 22
    {
        return Err(invalid("Choose a ZIP file up to 256 MiB"));
    }
    let chain = parent_chain(root, directory)?;
    let parent = chain.last().unwrap();
    let meta = parent
        .symlink_metadata(name)
        .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() != expected_size {
        return Err(conflict("ZIP source changed; refresh Explorer"));
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_fs_ext::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let mut file = parent
        .open_with(name, &options)
        .map_err(|e| WorkspaceFileError::from_io(e, path))?
        .into_std();
    let before = file
        .metadata()
        .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    if !before.is_file() || before.len() != expected_size {
        return Err(conflict("ZIP source changed"));
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(expected_size as usize + 1)
        .map_err(|_| invalid("Not enough ZIP review memory"))?;
    (&mut file)
        .take(expected_size + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    let after = file
        .metadata()
        .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    if bytes.len() as u64 != expected_size
        || before.len() != after.len()
        || before.modified().ok() != after.modified().ok()
    {
        return Err(conflict("ZIP changed while reading"));
    }
    let count = preflight(&bytes)?;
    let sha256 = hex::encode(Sha256::digest(&bytes));
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;
    if archive.len() != count {
        return Err(invalid("ZIP entry count differs"));
    }
    let mut expanded = 0u64;
    let mut paths = 0usize;
    let mut nodes = BTreeMap::new();
    for i in 0..count {
        let entry = archive.by_index(i).map_err(zip_error)?;
        let name = std::str::from_utf8(entry.name_raw())
            .map_err(|_| invalid("ZIP names must be UTF-8 or ASCII"))?;
        if entry.name() != name
            || entry.encrypted()
            || entry.is_symlink()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err(invalid(
                "ZIP contains unsupported names, links, encryption or compression",
            ));
        }
        let directory = name.ends_with('/');
        let path = if directory {
            &name[..name.len() - 1]
        } else {
            name
        };
        if path.is_empty()
            || path.len() > 4096
            || path.contains('\u{fffd}')
            || !path.split('/').all(safe_component)
            || path.split('/').count() > MAX_ZIP_DEPTH
        {
            return Err(invalid("ZIP contains unsafe or protected paths"));
        }
        if let Some(mode) = entry.unix_mode() {
            let kind = mode & 0o170000;
            if kind != 0 && kind != if directory { 0o040000 } else { 0o100000 } {
                return Err(invalid("ZIP contains a non-regular entry"));
            }
        }
        if (directory && entry.size() != 0)
            || entry.size() > MAX_ZIP_EXPANDED_BYTES.saturating_sub(expanded)
        {
            return Err(invalid("ZIP exceeds expanded size limit"));
        }
        expanded += entry.size();
        for (offset, _) in path.match_indices('/') {
            add_node(&mut nodes, &path[..offset], true, 0, None, &mut paths)?;
        }
        add_node(
            &mut nodes,
            path,
            directory,
            entry.size(),
            Some(i),
            &mut paths,
        )?;
    }
    let inventory = WorkspaceZipInventory {
        relative_path: path.to_owned(),
        size_bytes: expected_size,
        sha256,
        expanded_bytes: expanded,
        entries: nodes.values().map(|n| n.entry.clone()).collect(),
    };
    Ok(Snapshot {
        archive,
        inventory,
        nodes,
    })
}

pub fn inspect_workspace_zip(
    root: &WorkspaceFileRoot,
    path: &str,
    size: u64,
) -> Result<WorkspaceZipInventory, WorkspaceFileError> {
    Ok(load(root, path, size)?.inventory)
}

fn chain_identity(chain: &[Dir], context: &str) -> Result<u64, WorkspaceFileError> {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for dir in chain {
        directory_identity(dir, context)?.hash(&mut hash);
    }
    Ok(hash.finish())
}

fn free_name(parent: &Dir, name: &str) -> Result<(), WorkspaceFileError> {
    ensure_free(parent, name)?;
    let folded = name.to_lowercase();
    for (i, entry) in parent
        .entries()
        .map_err(|e| WorkspaceFileError::from_io(e, name))?
        .enumerate()
    {
        if i >= MAX_REMOTE_DIRECTORY_SCAN_ENTRIES {
            return Err(invalid("Destination directory is too large to review"));
        }
        if entry
            .map_err(|e| WorkspaceFileError::from_io(e, name))?
            .file_name()
            .to_string_lossy()
            .to_lowercase()
            == folded
        {
            return Err(conflict("Destination exists; choose a new folder name"));
        }
    }
    Ok(())
}

fn review_snapshot(
    root: &WorkspaceFileRoot,
    inventory: WorkspaceZipInventory,
    directory: &str,
    name: &str,
) -> Result<WorkspaceZipReview, WorkspaceFileError> {
    if !safe_directory(directory) || !safe_component(name) {
        return Err(invalid("Invalid ZIP destination"));
    }
    let destination = if directory.is_empty() {
        name.to_owned()
    } else {
        format!("{directory}/{name}")
    };
    if destination.len() > 4096
        || inventory
            .entries
            .iter()
            .any(|e| destination.len() + 1 + e.relative_path.len() > 4096)
    {
        return Err(invalid("Extracted paths exceed supported length"));
    }
    let chain = parent_chain(root, directory)?;
    free_name(chain.last().unwrap(), name)?;
    Ok(WorkspaceZipReview {
        inventory,
        destination,
        parent_identity: chain_identity(&chain, directory)?,
    })
}

pub fn review_workspace_zip(
    root: &WorkspaceFileRoot,
    path: &str,
    size: u64,
    directory: &str,
    name: &str,
    expected_sha: &str,
) -> Result<WorkspaceZipReview, WorkspaceFileError> {
    let inventory = inspect_workspace_zip(root, path, size)?;
    if inventory.sha256 != expected_sha {
        return Err(conflict("ZIP changed; inspect its contents again"));
    }
    review_snapshot(root, inventory, directory, name)
}

fn open_stage_parent(stage: &Dir, path: &str) -> Result<Dir, WorkspaceFileError> {
    let mut current = stage
        .try_clone()
        .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    for name in path.split('/').filter(|n| !n.is_empty()) {
        current = current
            .open_dir_nofollow(name)
            .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    }
    Ok(current)
}

pub fn extract_workspace_zip(
    root: &WorkspaceFileRoot,
    path: &str,
    size: u64,
    directory: &str,
    name: &str,
    expected: &WorkspaceZipReview,
) -> Result<String, WorkspaceFileError> {
    let mut snapshot = load(root, path, size)?;
    if review_snapshot(root, snapshot.inventory.clone(), directory, name)? != *expected {
        return Err(conflict("ZIP or destination changed; review again"));
    }
    let parents = parent_chain(root, directory)?;
    if chain_identity(&parents, directory)? != expected.parent_identity {
        return Err(conflict("Destination parent changed"));
    }
    let parent = parents.last().unwrap();
    free_name(parent, name)?;
    let stage_name = format!(".alera-mobile-zip-{}.tmp", Uuid::new_v4());
    parent
        .create_dir(&stage_name)
        .map_err(|e| WorkspaceFileError::from_io(e, "ZIP staging"))?;
    let stage = parent
        .open_dir_nofollow(&stage_name)
        .map_err(|e| WorkspaceFileError::from_io(e, "ZIP staging"))?;
    let identity = hash_identity(&directory_identity(&stage, "ZIP staging")?);
    let result = (|| {
        let mut expanded = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        let mut content = Sha256::new();
        // Match the independent directory-copy tree digest's depth-first
        // component order, with the parent always preceding descendants.
        let mut ordered = snapshot.nodes.values().collect::<Vec<_>>();
        ordered.sort_by(|a, b| {
            a.entry
                .relative_path
                .split('/')
                .cmp(b.entry.relative_path.split('/'))
        });
        for node in ordered {
            let entry = &node.entry;
            hash_field(&mut content, entry.relative_path.as_bytes());
            let (dir, leaf) = entry
                .relative_path
                .rsplit_once('/')
                .unwrap_or(("", &entry.relative_path));
            let target = open_stage_parent(&stage, dir)?;
            if entry.is_directory {
                hash_field(&mut content, b"directory");
                // Verify explicit empty directory streams too (including CRC).
                if let Some(index) = node.index {
                    let mut input = snapshot.archive.by_index(index).map_err(zip_error)?;
                    if input
                        .read(&mut buffer[..1])
                        .map_err(|e| WorkspaceFileError::from_io(e, "ZIP directory CRC"))?
                        != 0
                    {
                        return Err(invalid("ZIP directory contains file bytes"));
                    }
                }
                target
                    .create_dir(leaf)
                    .map_err(|e| WorkspaceFileError::from_io(e, &entry.relative_path))?;
                continue;
            }
            let mut input = snapshot
                .archive
                .by_index(node.index.unwrap())
                .map_err(zip_error)?;
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true).follow(FollowSymlinks::No);
            let mut output = target
                .open_with(leaf, &opts)
                .map_err(|e| WorkspaceFileError::from_io(e, &entry.relative_path))?;
            let mut written = 0u64;
            let mut file_digest = Sha256::new();
            hash_field(&mut content, b"file");
            loop {
                // Read to EOF, including the decoder's CRC check. Bound every
                // write independently of attacker-controlled declared sizes.
                let n = input
                    .read(&mut buffer)
                    .map_err(|e| WorkspaceFileError::from_io(e, "ZIP data/CRC"))?;
                if n == 0 {
                    break;
                }
                written += n as u64;
                expanded += n as u64;
                if written > entry.size_bytes || expanded > MAX_ZIP_EXPANDED_BYTES {
                    return Err(invalid("ZIP expanded data exceeds reviewed size"));
                }
                output
                    .write_all(&buffer[..n])
                    .map_err(|e| WorkspaceFileError::from_io(e, &entry.relative_path))?;
                file_digest.update(&buffer[..n]);
            }
            if written != entry.size_bytes {
                return Err(invalid("ZIP expanded file length differs"));
            }
            output
                .sync_all()
                .map_err(|e| WorkspaceFileError::from_io(e, &entry.relative_path))?;
            hash_field(&mut content, &written.to_le_bytes());
            hash_field(&mut content, &file_digest.finalize());
        }
        if expanded != expected.inventory.expanded_bytes {
            return Err(invalid("ZIP expanded length differs"));
        }
        let staged = copy_directory::inspect_copy_tree(&stage, None, &expected.destination)?;
        if staged.entries != expected.inventory.entries.len()
            || staged.total_bytes != expanded
            || staged.content_sha256 != hex::encode(content.finalize())
        {
            return Err(conflict("Staged ZIP tree changed"));
        }
        drop(stage);
        let fresh = parent_chain(root, directory)?;
        if chain_identity(&fresh, directory)? != expected.parent_identity {
            return Err(conflict("Destination parent changed"));
        }
        let fresh = fresh.last().unwrap();
        free_name(fresh, name)?;
        rename_no_replace(root, fresh, &stage_name, fresh, directory, name, identity)?;
        let published = fresh
            .open_dir_nofollow(name)
            .map_err(|_| conflict("ZIP extraction is unconfirmed; refresh"))?;
        let actual = copy_directory::inspect_copy_tree(&published, None, &expected.destination)?;
        if actual.identity_hash != identity
            || actual.content_sha256 != staged.content_sha256
            || actual.entries != staged.entries
            || actual.total_bytes != staged.total_bytes
        {
            return Err(conflict("ZIP extraction is unconfirmed; refresh"));
        }
        Ok(expected.destination.clone())
    })();
    if result.is_err() {
        let owned = parent
            .open_dir_nofollow(&stage_name)
            .ok()
            .and_then(|dir| directory_identity(&dir, "ZIP staging").ok())
            .is_some_and(|id| hash_identity(&id) == identity);
        if owned {
            let _ = parent.remove_dir_all(&stage_name);
        }
    }
    result
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn make(path: &Path, entries: &[(&str, Option<&[u8]>)], method: CompressionMethod) {
        let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(method);
        for (name, data) in entries {
            if let Some(data) = data {
                zip.start_file(*name, options).unwrap();
                zip.write_all(data).unwrap();
            } else {
                zip.add_directory(*name, options).unwrap();
            }
        }
        zip.finish().unwrap();
    }

    #[test]
    fn stored_and_deflated_zip_preserve_unicode_empty_and_implicit_folders() {
        for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
            let temp = tempfile::tempdir().unwrap();
            let src = temp.path().join("source.zip");
            make(
                &src,
                &[
                    ("資料/photo.bin", Some(&[0, 255, 128])),
                    ("empty/", None),
                    ("zero.txt", Some(b"")),
                ],
                method,
            );
            let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
            let size = fs::metadata(&src).unwrap().len();
            let inventory = inspect_workspace_zip(&root, "source.zip", size).unwrap();
            assert_eq!(inventory.entries.len(), 4);
            assert_eq!(inventory.expanded_bytes, 3);
            assert!(!temp.path().join("out").exists());
            let review =
                review_workspace_zip(&root, "source.zip", size, "", "out", &inventory.sha256)
                    .unwrap();
            assert_eq!(
                extract_workspace_zip(&root, "source.zip", size, "", "out", &review).unwrap(),
                "out"
            );
            assert_eq!(
                fs::read(temp.path().join("out/資料/photo.bin")).unwrap(),
                [0, 255, 128]
            );
            assert!(temp.path().join("out/empty").is_dir());
            assert_eq!(
                fs::metadata(temp.path().join("out/zero.txt"))
                    .unwrap()
                    .len(),
                0
            );
            assert!(src.exists());
            assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 2);
        }
    }

    #[test]
    fn unsafe_paths_case_duplicates_and_file_directory_collisions_fail_review() {
        for names in [
            vec!["../outside"],
            vec!["/absolute"],
            vec!["C:/file"],
            vec![".git/config"],
            vec!["CON.txt"],
            vec!["a", "a/b"],
            vec!["A/x", "a/y"],
            vec!["a", "A"],
        ] {
            let temp = tempfile::tempdir().unwrap();
            let src = temp.path().join("source.zip");
            let entries = names
                .iter()
                .map(|name| (*name, Some(&b"x"[..])))
                .collect::<Vec<_>>();
            make(&src, &entries, CompressionMethod::Stored);
            let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
            assert!(
                inspect_workspace_zip(&root, "source.zip", fs::metadata(src).unwrap().len())
                    .is_err(),
                "{names:?}"
            );
            assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn stale_source_and_existing_destination_never_overwrite() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("source.zip");
        make(&src, &[("a", Some(b"abc"))], CompressionMethod::Stored);
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let size = fs::metadata(&src).unwrap().len();
        let inventory = inspect_workspace_zip(&root, "source.zip", size).unwrap();
        let review =
            review_workspace_zip(&root, "source.zip", size, "", "out", &inventory.sha256).unwrap();
        fs::create_dir(temp.path().join("out")).unwrap();
        fs::write(temp.path().join("out/keep"), b"keep").unwrap();
        assert!(extract_workspace_zip(&root, "source.zip", size, "", "out", &review).is_err());
        assert_eq!(fs::read(temp.path().join("out/keep")).unwrap(), b"keep");
        fs::remove_dir_all(temp.path().join("out")).unwrap();
        make(&src, &[("a", Some(b"xyz"))], CompressionMethod::Stored);
        assert!(extract_workspace_zip(&root, "source.zip", size, "", "out", &review).is_err());
        assert!(!temp.path().join("out").exists());
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn corrupt_crc_never_publishes_partial_tree() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("source.zip");
        make(
            &src,
            &[("a", Some(b"unique-test-payload"))],
            CompressionMethod::Stored,
        );
        let mut bytes = fs::read(&src).unwrap();
        let offset = bytes
            .windows(b"unique-test-payload".len())
            .position(|part| part == b"unique-test-payload")
            .unwrap();
        bytes[offset] ^= 1;
        fs::write(&src, &bytes).unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let size = bytes.len() as u64;
        let inventory = inspect_workspace_zip(&root, "source.zip", size).unwrap();
        let review =
            review_workspace_zip(&root, "source.zip", size, "", "out", &inventory.sha256).unwrap();
        assert!(extract_workspace_zip(&root, "source.zip", size, "", "out", &review).is_err());
        assert!(!temp.path().join("out").exists());
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn declared_size_limits_special_entries_and_malformed_central_directory_are_refused() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("source.zip");
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        make(&src, &[("a", Some(b"abc"))], CompressionMethod::Stored);
        let original = fs::read(&src).unwrap();
        let central = original
            .windows(4)
            .position(|b| b == b"PK\x01\x02")
            .unwrap();
        let end = original.len() - 22;
        for (offset, value) in [
            (
                central + 24,
                (MAX_ZIP_EXPANDED_BYTES as u32 + 1).to_le_bytes().to_vec(),
            ),
            (
                central + 38,
                0o120777u32.wrapping_shl(16).to_le_bytes().to_vec(),
            ),
            (end + 10, 1025u16.to_le_bytes().to_vec()),
            (end + 4, 1u16.to_le_bytes().to_vec()),
            (central + 8, 1u16.to_le_bytes().to_vec()),
        ] {
            let mut bytes = original.clone();
            bytes[central + 5] = 3; // Unix creator: external mode identifies symlinks.
            bytes[offset..offset + value.len()].copy_from_slice(&value);
            fs::write(&src, &bytes).unwrap();
            assert!(
                inspect_workspace_zip(&root, "source.zip", bytes.len() as u64).is_err(),
                "mutation at {offset}"
            );
        }
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn destination_parent_identity_and_case_collisions_are_rechecked() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("source.zip");
        fs::create_dir(temp.path().join("target")).unwrap();
        make(
            &src,
            &[("a/z", Some(b"abc")), ("a-b", Some(b"xyz"))],
            CompressionMethod::Deflated,
        );
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let size = fs::metadata(&src).unwrap().len();
        let inventory = inspect_workspace_zip(&root, "source.zip", size).unwrap();
        let review = review_workspace_zip(
            &root,
            "source.zip",
            size,
            "target",
            "out",
            &inventory.sha256,
        )
        .unwrap();
        fs::rename(temp.path().join("target"), temp.path().join("old-target")).unwrap();
        fs::create_dir(temp.path().join("target")).unwrap();
        assert!(
            extract_workspace_zip(&root, "source.zip", size, "target", "out", &review).is_err()
        );
        assert!(!temp.path().join("target/out").exists());
        fs::create_dir(temp.path().join("target/OUT")).unwrap();
        assert!(review_workspace_zip(
            &root,
            "source.zip",
            size,
            "target",
            "out",
            &inventory.sha256
        )
        .is_err());
        fs::remove_dir(temp.path().join("target/OUT")).unwrap();
        let fresh = review_workspace_zip(
            &root,
            "source.zip",
            size,
            "target",
            "out",
            &inventory.sha256,
        )
        .unwrap();
        extract_workspace_zip(&root, "source.zip", size, "target", "out", &fresh).unwrap();
        assert_eq!(
            fs::read(temp.path().join("target/out/a/z")).unwrap(),
            b"abc"
        );
        assert_eq!(
            fs::read(temp.path().join("target/out/a-b")).unwrap(),
            b"xyz"
        );
    }
}
