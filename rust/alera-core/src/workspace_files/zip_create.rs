//! Create a reviewed ZIP on the Host without downloading sources to mobile.
use super::*;
use std::collections::HashSet;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

pub const MAX_ZIP_CREATE_ROOTS: usize = 50;
const MAX_ENTRIES: usize = 1024;
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_PATH_BYTES: usize = 64 * 1024;
const MAX_DEPTH: usize = 24;
const MAX_SCAN: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceZipCreateRoot {
    pub name: String,
    pub is_directory: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceZipCreateReview {
    pub source_directory: String,
    pub roots: Vec<WorkspaceZipCreateRoot>,
    pub show_hidden: bool,
    pub destination: String,
    pub entries: Vec<WorkspaceZipEntry>,
    pub expanded_bytes: u64,
    pub source_sha256: String,
    pub parent_identity: u64,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceZipCreateReceipt {
    pub destination: String,
    pub size_bytes: u64,
    pub sha256: String,
}

fn io(error: std::io::Error, path: &str) -> WorkspaceFileError {
    WorkspaceFileError::from_io(error, path)
}
fn zip_error(_: zip::result::ZipError) -> WorkspaceFileError {
    invalid("Could not create or verify ZIP")
}
fn chain_hash(chain: &[Dir], path: &str) -> Result<u64, WorkspaceFileError> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for dir in chain {
        directory_identity(dir, path)?.hash(&mut hasher);
    }
    Ok(hasher.finish())
}
fn file_handle(file: &fs::File, path: &str) -> Result<Handle, WorkspaceFileError> {
    Handle::from_file(file.try_clone().map_err(|e| io(e, path))?).map_err(|e| io(e, path))
}
fn open_file(dir: &Dir, name: &str, path: &str) -> Result<fs::File, WorkspaceFileError> {
    reject_workspace_symlink(dir, std::ffi::OsStr::new(name), path)?;
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_fs_ext::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = dir
        .open_with(name, &options)
        .map_err(|e| io(e, path))?
        .into_std();
    if !file.metadata().map_err(|e| io(e, path))?.is_file() {
        return Err(invalid("ZIP source is not a regular file"));
    }
    Ok(file)
}
fn free(parent: &Dir, name: &str) -> Result<(), WorkspaceFileError> {
    ensure_free(parent, name)?;
    let folded = name.to_lowercase();
    for (i, entry) in parent.entries().map_err(|e| io(e, name))?.enumerate() {
        if i >= MAX_SCAN {
            return Err(invalid("Destination directory exceeds scan limit"));
        }
        if entry
            .map_err(|e| io(e, name))?
            .file_name()
            .to_string_lossy()
            .to_lowercase()
            == folded
        {
            return Err(conflict("Destination exists; choose another ZIP name"));
        }
    }
    Ok(())
}
fn destination(
    source_directory: &str,
    roots: &[WorkspaceZipCreateRoot],
    directory: &str,
    name: &str,
    show_hidden: bool,
) -> Result<String, WorkspaceFileError> {
    if !cfg!(any(windows, target_os = "linux")) {
        return Err(invalid("ZIP creation is unavailable on this Host"));
    }
    if !safe_directory(source_directory)
        || !safe_directory(directory)
        || !safe_component(name)
        || !name.to_ascii_lowercase().ends_with(".zip")
        || roots.is_empty()
        || roots.len() > MAX_ZIP_CREATE_ROOTS
    {
        return Err(invalid("Invalid ZIP selection or destination"));
    }
    let target = if directory.is_empty() {
        name.to_owned()
    } else {
        format!("{directory}/{name}")
    };
    if target.len() > 4096 {
        return Err(invalid("ZIP destination path is too long"));
    }
    let mut seen = HashSet::new();
    let mut bytes = 0u64;
    for selected in roots {
        if !safe_component(&selected.name)
            || selected.name.contains('\u{fffd}')
            || (!show_hidden && selected.name.starts_with('.'))
            || !seen.insert(selected.name.to_lowercase())
            || (selected.is_directory && selected.size_bytes != 0)
            || selected.size_bytes > MAX_BYTES.saturating_sub(bytes)
        {
            return Err(invalid("Invalid or conflicting selected ZIP roots"));
        }
        bytes += selected.size_bytes;
        let source = if source_directory.is_empty() {
            selected.name.clone()
        } else {
            format!("{source_directory}/{}", selected.name)
        };
        let folded = source.to_lowercase();
        let target_folded = target.to_lowercase();
        if source.len() > 4096
            || target_folded == folded
            || target_folded.starts_with(&format!("{folded}/"))
        {
            return Err(invalid("ZIP destination cannot be inside the selection"));
        }
    }
    Ok(target)
}

struct Scan {
    entries: Vec<WorkspaceZipEntry>,
    digests: Vec<Option<String>>,
    hash: Sha256,
    names: HashSet<String>,
    bytes: u64,
    path_bytes: usize,
    scanned: usize,
    show_hidden: bool,
}
impl Scan {
    fn new(show_hidden: bool) -> Self {
        Self {
            entries: Vec::new(),
            digests: Vec::new(),
            hash: Sha256::new(),
            names: HashSet::new(),
            bytes: 0,
            path_bytes: 0,
            scanned: 0,
            show_hidden,
        }
    }
    fn add(&mut self, path: &str, directory: bool, size: u64) -> Result<(), WorkspaceFileError> {
        self.path_bytes += path.len();
        if self.entries.len() >= MAX_ENTRIES
            || self.path_bytes > MAX_PATH_BYTES
            || path.len() > 4096
            || path.split('/').count() > MAX_DEPTH
            || size > MAX_BYTES.saturating_sub(self.bytes)
            || !self.names.insert(path.to_lowercase())
        {
            return Err(invalid(
                "ZIP selection exceeds limits or contains conflicting names",
            ));
        }
        self.bytes += size;
        hash_field(&mut self.hash, path.as_bytes());
        hash_field(
            &mut self.hash,
            if directory { b"directory" } else { b"file" },
        );
        hash_field(&mut self.hash, &size.to_le_bytes());
        self.entries.push(WorkspaceZipEntry {
            relative_path: path.to_owned(),
            is_directory: directory,
            size_bytes: size,
        });
        Ok(())
    }
}

fn scan_entry(
    parent: &Dir,
    name: &str,
    path: &str,
    expected: Option<&WorkspaceZipCreateRoot>,
    scan: &mut Scan,
    writer: &mut Option<ZipWriter<fs::File>>,
) -> Result<(), WorkspaceFileError> {
    if !safe_component(name) || name.contains('\u{fffd}') {
        return Err(invalid("ZIP contains an unsafe name"));
    }
    reject_workspace_symlink(parent, std::ffi::OsStr::new(name), path)?;
    let meta = parent.symlink_metadata(name).map_err(|e| io(e, path))?;
    if let Some(selected) = expected {
        if selected.is_directory != meta.is_dir()
            || (!selected.is_directory && (!meta.is_file() || selected.size_bytes != meta.len()))
        {
            return Err(conflict("Selected ZIP source changed; select again"));
        }
    }
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    if meta.is_dir() {
        scan.add(path, true, 0)?;
        let child = parent.open_dir_nofollow(name).map_err(|e| io(e, path))?;
        let identity = directory_identity(&child, path)?;
        hash_field(&mut scan.hash, &hash_identity(&identity).to_le_bytes());
        match child.symlink_metadata(".git") {
            Ok(_) => return Err(invalid("Nested Git repositories cannot be archived")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io(e, path)),
        }
        if let Some(zip) = writer.as_mut() {
            zip.add_directory(format!("{path}/"), options)
                .map_err(zip_error)?;
        }
        scan.digests.push(None);
        let mut names = Vec::new();
        for item in child.entries().map_err(|e| io(e, path))? {
            scan.scanned += 1;
            if scan.scanned > MAX_SCAN {
                return Err(invalid("ZIP directory scan exceeds limit"));
            }
            let name = item
                .map_err(|e| io(e, path))?
                .file_name()
                .into_string()
                .map_err(|_| invalid("ZIP contains a non-UTF-8 name"))?;
            if is_protected_workspace_path(Path::new(&name))
                || (!scan.show_hidden && name.starts_with('.'))
            {
                continue;
            }
            if !safe_component(&name) || name.contains('\u{fffd}') {
                return Err(invalid("ZIP contains an unsafe name"));
            }
            names.push(name);
            if names.len() > MAX_ENTRIES {
                return Err(invalid("ZIP directory contains too many entries"));
            }
        }
        names.sort_unstable();
        for leaf in names {
            scan_entry(&child, &leaf, &format!("{path}/{leaf}"), None, scan, writer)?;
        }
        let fresh = parent.open_dir_nofollow(name).map_err(|e| io(e, path))?;
        if directory_identity(&fresh, path)? != identity {
            return Err(conflict("ZIP source directory changed"));
        }
    } else if meta.is_file() {
        scan.add(path, false, meta.len())?;
        let mut input = open_file(parent, name, path)?;
        let identity = file_handle(&input, path)?;
        let before = input.metadata().map_err(|e| io(e, path))?;
        if before.len() != meta.len() {
            return Err(conflict("ZIP source changed"));
        }
        hash_field(&mut scan.hash, &hash_identity(&identity).to_le_bytes());
        hash_field(
            &mut scan.hash,
            format!("{:?}", before.modified().ok()).as_bytes(),
        );
        if let Some(zip) = writer.as_mut() {
            zip.start_file(path, options).map_err(zip_error)?;
        }
        let mut digest = Sha256::new();
        let mut count = 0u64;
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let n = input.read(&mut buffer).map_err(|e| io(e, path))?;
            if n == 0 {
                break;
            }
            count += n as u64;
            if count > before.len() {
                return Err(conflict("ZIP source grew"));
            }
            digest.update(&buffer[..n]);
            if let Some(zip) = writer.as_mut() {
                zip.write_all(&buffer[..n]).map_err(|e| io(e, path))?;
            }
        }
        let after = input.metadata().map_err(|e| io(e, path))?;
        if count != before.len()
            || after.len() != before.len()
            || before.modified().ok() != after.modified().ok()
            || file_handle(&open_file(parent, name, path)?, path)? != identity
        {
            return Err(conflict("ZIP source changed while reading"));
        }
        let digest = hex::encode(digest.finalize());
        hash_field(&mut scan.hash, digest.as_bytes());
        scan.digests.push(Some(digest));
    } else {
        return Err(invalid("ZIP contains a link or special file"));
    }
    Ok(())
}

fn scan_selection(
    root: &WorkspaceFileRoot,
    source_directory: &str,
    roots: &[WorkspaceZipCreateRoot],
    show_hidden: bool,
    writer: &mut Option<ZipWriter<fs::File>>,
) -> Result<Scan, WorkspaceFileError> {
    let chain = parent_chain(root, source_directory)?;
    let mut scan = Scan::new(show_hidden);
    hash_field(
        &mut scan.hash,
        &chain_hash(&chain, source_directory)?.to_le_bytes(),
    );
    let mut selected = roots.iter().collect::<Vec<_>>();
    selected.sort_by(|a, b| a.name.cmp(&b.name));
    for item in selected {
        scan_entry(
            chain.last().unwrap(),
            &item.name,
            &item.name,
            Some(item),
            &mut scan,
            writer,
        )?;
    }
    Ok(scan)
}
fn fingerprint(scan: &Scan) -> String {
    hex::encode(scan.hash.clone().finalize())
}

pub fn review_workspace_zip_create(
    root: &WorkspaceFileRoot,
    source_directory: &str,
    roots: &[WorkspaceZipCreateRoot],
    show_hidden: bool,
    directory: &str,
    name: &str,
) -> Result<WorkspaceZipCreateReview, WorkspaceFileError> {
    let target = destination(source_directory, roots, directory, name, show_hidden)?;
    let parents = parent_chain(root, directory)?;
    free(parents.last().unwrap(), name)?;
    let scan = scan_selection(root, source_directory, roots, show_hidden, &mut None)?;
    let sha = fingerprint(&scan);
    Ok(WorkspaceZipCreateReview {
        source_directory: source_directory.into(),
        roots: roots.to_vec(),
        show_hidden,
        destination: target,
        entries: scan.entries,
        expanded_bytes: scan.bytes,
        source_sha256: sha,
        parent_identity: chain_hash(&parents, directory)?,
    })
}
fn matches(scan: &Scan, review: &WorkspaceZipCreateReview) -> bool {
    scan.entries == review.entries
        && scan.bytes == review.expanded_bytes
        && fingerprint(scan) == review.source_sha256
}
fn verify_archive(file: &mut fs::File, scan: &Scan) -> Result<(u64, String), WorkspaceFileError> {
    file.sync_all().map_err(|e| io(e, "ZIP staging"))?;
    let length = file.metadata().map_err(|e| io(e, "ZIP staging"))?.len();
    if length < 22 || length > MAX_BYTES {
        return Err(invalid("Created ZIP exceeds 256 MiB"));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|e| io(e, "ZIP staging"))?;
    {
        let mut archive = ZipArchive::new(&mut *file).map_err(zip_error)?;
        if archive.len() != scan.entries.len() {
            return Err(conflict("ZIP entry count differs"));
        }
        let mut buffer = [0u8; 64 * 1024];
        for (i, entry) in scan.entries.iter().enumerate() {
            let mut actual = archive.by_index(i).map_err(zip_error)?;
            let expected = if entry.is_directory {
                format!("{}/", entry.relative_path)
            } else {
                entry.relative_path.clone()
            };
            if actual.name() != expected
                || actual.is_dir() != entry.is_directory
                || actual.size() != entry.size_bytes
            {
                return Err(conflict("ZIP entry metadata differs"));
            }
            let mut digest = Sha256::new();
            let mut count = 0u64;
            loop {
                let n = actual.read(&mut buffer).map_err(|e| io(e, "ZIP CRC"))?;
                if n == 0 {
                    break;
                }
                count += n as u64;
                if count > entry.size_bytes {
                    return Err(conflict("ZIP content size differs"));
                }
                digest.update(&buffer[..n]);
            }
            if count != entry.size_bytes
                || scan.digests[i]
                    .as_ref()
                    .is_some_and(|sha| *sha != hex::encode(digest.finalize()))
            {
                return Err(conflict("ZIP contents differ from reviewed source"));
            }
        }
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|e| io(e, "ZIP staging"))?;
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer).map_err(|e| io(e, "ZIP staging"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > length {
            return Err(conflict("ZIP staging length changed"));
        }
        hash.update(&buffer[..n]);
    }
    if total != length {
        return Err(conflict("ZIP staging length changed"));
    }
    Ok((length, hex::encode(hash.finalize())))
}

pub fn create_workspace_zip(
    root: &WorkspaceFileRoot,
    source_directory: &str,
    roots: &[WorkspaceZipCreateRoot],
    show_hidden: bool,
    directory: &str,
    name: &str,
    review: &WorkspaceZipCreateReview,
) -> Result<WorkspaceZipCreateReceipt, WorkspaceFileError> {
    let target = destination(source_directory, roots, directory, name, show_hidden)?;
    if target != review.destination
        || source_directory != review.source_directory
        || roots != review.roots
        || show_hidden != review.show_hidden
    {
        return Err(conflict("ZIP selection differs from review"));
    }
    let parents = parent_chain(root, directory)?;
    if chain_hash(&parents, directory)? != review.parent_identity {
        return Err(conflict("ZIP destination parent changed"));
    }
    let parent = parents.last().unwrap();
    free(parent, name)?;
    let stage = format!(".alera-mobile-zip-{}.tmp", Uuid::new_v4());
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    let staged = parent
        .open_with(&stage, &options)
        .map_err(|e| io(e, "ZIP staging"))?
        .into_std();
    let identity = file_handle(&staged, "ZIP staging")?;
    let result = (|| {
        let mut writer = Some(ZipWriter::new(staged));
        let scan = scan_selection(root, source_directory, roots, show_hidden, &mut writer)?;
        if !matches(&scan, review) {
            return Err(conflict("ZIP sources changed; review again"));
        }
        let mut file = writer.take().unwrap().finish().map_err(zip_error)?;
        let (size, sha) = verify_archive(&mut file, &scan)?;
        if !matches(
            &scan_selection(root, source_directory, roots, show_hidden, &mut None)?,
            review,
        ) {
            return Err(conflict("ZIP source inventory changed during compression"));
        }
        drop(file);
        let fresh = parent_chain(root, directory)?;
        if chain_hash(&fresh, directory)? != review.parent_identity {
            return Err(conflict("ZIP destination parent changed"));
        }
        let fresh = fresh.last().unwrap();
        free(fresh, name)?;
        rename_entry_no_replace(
            fresh,
            &stage,
            fresh,
            &root.canonical_path().join(directory),
            name,
            hash_identity(&identity),
            false,
        )?;
        let published = open_file(fresh, name, &target)
            .map_err(|_| conflict("ZIP creation is unconfirmed; refresh"))?;
        if file_handle(&published, &target)? != identity
            || published.metadata().map_err(|e| io(e, &target))?.len() != size
        {
            return Err(conflict("ZIP creation is unconfirmed; refresh"));
        }
        Ok(WorkspaceZipCreateReceipt {
            destination: target,
            size_bytes: size,
            sha256: sha,
        })
    })();
    if result.is_err()
        && open_file(parent, &stage, "ZIP staging")
            .ok()
            .and_then(|file| file_handle(&file, "ZIP staging").ok())
            .as_ref()
            == Some(&identity)
    {
        let _ = parent.remove_file(&stage);
    }
    result
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    fn selection(name: &str, directory: bool, size: u64) -> WorkspaceZipCreateRoot {
        WorkspaceZipCreateRoot {
            name: name.into(),
            is_directory: directory,
            size_bytes: size,
        }
    }
    #[test]
    fn create_round_trip_preserves_sources_and_empty_folders() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("assets/empty")).unwrap();
        fs::write(tmp.path().join("assets/資料.bin"), [0, 255, 128]).unwrap();
        fs::write(tmp.path().join("assets/.secret"), b"hidden").unwrap();
        fs::write(tmp.path().join("note.txt"), b"hi").unwrap();
        fs::create_dir(tmp.path().join("out")).unwrap();
        let root = open_workspace_file_root(&tmp.path().to_string_lossy()).unwrap();
        let roots = [
            selection("assets", true, 0),
            selection("note.txt", false, 2),
        ];
        let review =
            review_workspace_zip_create(&root, "", &roots, false, "out", "selected.zip").unwrap();
        assert_eq!(review.expanded_bytes, 5);
        assert_eq!(review.entries.len(), 4);
        assert!(!tmp.path().join("out/selected.zip").exists());
        let receipt =
            create_workspace_zip(&root, "", &roots, false, "out", "selected.zip", &review).unwrap();
        let inventory =
            inspect_workspace_zip(&root, "out/selected.zip", receipt.size_bytes).unwrap();
        assert_eq!(inventory.sha256, receipt.sha256);
        assert_eq!(inventory.expanded_bytes, 5);
        let extract = review_workspace_zip(
            &root,
            "out/selected.zip",
            receipt.size_bytes,
            "",
            "expanded",
            &receipt.sha256,
        )
        .unwrap();
        extract_workspace_zip(
            &root,
            "out/selected.zip",
            receipt.size_bytes,
            "",
            "expanded",
            &extract,
        )
        .unwrap();
        assert_eq!(
            fs::read(tmp.path().join("expanded/assets/資料.bin")).unwrap(),
            [0, 255, 128]
        );
        assert!(tmp.path().join("expanded/assets/empty").is_dir());
        assert!(!tmp.path().join("expanded/assets/.secret").exists());
        assert_eq!(
            fs::read(tmp.path().join("assets/.secret")).unwrap(),
            b"hidden"
        );
        assert_eq!(fs::read(tmp.path().join("note.txt")).unwrap(), b"hi");
        let hidden =
            review_workspace_zip_create(&root, "", &roots, true, "out", "hidden.zip").unwrap();
        assert_eq!(hidden.expanded_bytes, 11);
        assert!(
            create_workspace_zip(&root, "", &roots, false, "out", "selected.zip", &review).is_err()
        );
        assert_eq!(fs::read_dir(tmp.path().join("out")).unwrap().count(), 1);
    }
    #[test]
    fn changed_content_and_invalid_selection_leave_no_archive() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("assets")).unwrap();
        fs::write(tmp.path().join("assets/file"), b"abc").unwrap();
        let root = open_workspace_file_root(&tmp.path().to_string_lossy()).unwrap();
        let roots = [selection("assets", true, 0)];
        let review = review_workspace_zip_create(&root, "", &roots, false, "", "out.zip").unwrap();
        fs::write(tmp.path().join("assets/file"), b"xyz").unwrap();
        assert!(create_workspace_zip(&root, "", &roots, false, "", "out.zip", &review).is_err());
        assert!(!tmp.path().join("out.zip").exists());
        assert!(
            review_workspace_zip_create(&root, "", &roots, false, "assets", "out.zip").is_err()
        );
        assert!(review_workspace_zip_create(
            &root,
            "",
            &[selection("../assets", true, 0)],
            false,
            "",
            "out.zip"
        )
        .is_err());
        assert!(review_workspace_zip_create(
            &root,
            "",
            &[selection("assets", true, 0), selection("ASSETS", true, 0)],
            false,
            "",
            "out.zip"
        )
        .is_err());
        fs::create_dir(tmp.path().join("assets/.git")).unwrap();
        assert!(review_workspace_zip_create(&root, "", &roots, false, "", "out.zip").is_err());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
    #[test]
    fn collision_and_destination_parent_replacement_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("file"), b"x").unwrap();
        fs::create_dir(tmp.path().join("target")).unwrap();
        let root = open_workspace_file_root(&tmp.path().to_string_lossy()).unwrap();
        let roots = [selection("file", false, 1)];
        let review =
            review_workspace_zip_create(&root, "", &roots, false, "target", "out.zip").unwrap();
        fs::write(tmp.path().join("target/OUT.ZIP"), b"keep").unwrap();
        assert!(
            create_workspace_zip(&root, "", &roots, false, "target", "out.zip", &review).is_err()
        );
        assert_eq!(
            fs::read(tmp.path().join("target/OUT.ZIP")).unwrap(),
            b"keep"
        );
        fs::rename(tmp.path().join("target"), tmp.path().join("old")).unwrap();
        fs::create_dir(tmp.path().join("target")).unwrap();
        assert!(
            create_workspace_zip(&root, "", &roots, false, "target", "out.zip", &review).is_err()
        );
        assert_eq!(fs::read_dir(tmp.path().join("target")).unwrap().count(), 0);
    }

    #[test]
    fn root_count_declared_size_and_hidden_policy_are_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".secret"), b"hidden").unwrap();
        let root = open_workspace_file_root(&tmp.path().to_string_lossy()).unwrap();
        let hidden = [selection(".secret", false, 6)];
        assert!(review_workspace_zip_create(&root, "", &hidden, false, "", "out.zip").is_err());
        assert!(review_workspace_zip_create(&root, "", &hidden, true, "", "out.zip").is_ok());
        let too_many = (0..51)
            .map(|i| selection(&format!("file-{i}"), false, 0))
            .collect::<Vec<_>>();
        assert!(review_workspace_zip_create(&root, "", &too_many, true, "", "out.zip").is_err());
        let too_large = [selection("large", false, MAX_BYTES + 1)];
        assert!(review_workspace_zip_create(&root, "", &too_large, false, "", "out.zip").is_err());
        assert!(review_workspace_zip_create(
            &root,
            "",
            &[selection(".secret", false, 5)],
            true,
            "",
            "out.zip"
        )
        .is_err());
        assert!(review_workspace_zip_create(&root, "", &hidden, true, "", "out.txt").is_err());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
}
