//! Safety rules and filesystem storage for cross-Host attachments (`peer-files`).
//!
//! Another computer can write bytes into B's `peer-files` folder, so every
//! ID, filename, path component, symlink/reparse point, secret-file rule,
//! size limit, disk quota, and SHA-256 digest is checked here.
use super::file_handle_place::{identity, identity_at, lies_at};
use super::report_pictures::matches_image_magic;
use super::room_mentioned_files::is_secret;
use alera_core::runtime::prepare_private_runtime_directory;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf, Prefix};

pub(super) const PEER_FILES_DIR_NAME: &str = "peer-files";
/// Below the 1 MiB relay envelope limit once base64-encoded (~683 KiB).
pub(super) const PEER_FILE_CHUNK_BYTES: usize = 512 * 1024;
/// What this computer sends at once. The relay turns a computer away when ten
/// of its frames wait, and the largest part a computer accepts takes fifteen.
pub(super) const OUTGOING_CHUNK_BYTES: usize = 256 * 1024;
pub(super) const PEER_FILE_MAX_BYTES: u64 = 25 * 1024 * 1024;
pub(super) const PEER_FILES_MAX_PER_MESSAGE: usize = 20;
pub(super) const PEER_FILES_SOURCE_QUOTA_BYTES: u64 = 1024 * 1024 * 1024;
pub(super) const PEER_FILES_PENDING_TTL_HOURS: i64 = 24;
pub(super) const PEER_FILES_RETENTION_DAYS: i64 = 7;

const MAX_FILE_NAME_CHARS: usize = 80;
/// Linux takes 255 bytes, which 80 characters can exceed.
const MAX_FILE_NAME_BYTES: usize = 240;
const HASH_BUFFER_BYTES: usize = 64 * 1024;
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];
const WINDOWS_RESERVED_NAMES: [&str; 24] = [
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM1", "COM2", "COM3", "COM4", "COM5",
    "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8",
    "LPT9",
];

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

pub(super) fn is_canonical_uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|parsed| parsed.to_string() == value)
}

pub(super) fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn is_hidden_or_bidi(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'
        )
}

fn is_windows_reserved_name(name: &str) -> bool {
    // Windows looks past spaces before the dot and reads superscript digits
    // like plain ones.
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper: String = stem
        .chars()
        .map(|ch| match ch {
            '\u{b9}' => '1',
            '\u{b2}' => '2',
            '\u{b3}' => '3',
            ch => ch.to_ascii_uppercase(),
        })
        .collect();
    WINDOWS_RESERVED_NAMES.contains(&upper.as_str())
}

/// The start of `text` that fits, without an end Windows would drop.
fn start_within(text: &str, max_chars: usize, max_bytes: usize) -> &str {
    let mut end = 0;
    for (index, ch) in text.char_indices().take(max_chars) {
        if index + ch.len_utf8() > max_bytes {
            break;
        }
        end = index + ch.len_utf8();
    }
    text[..end].trim_end_matches(['.', ' '])
}

/// Shortens the name but keeps `suffix` and an ordinary extension.
fn fit_filename(name: &str, suffix: &str) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (1..=12).contains(&ext.chars().count()) => {
            (stem, format!(".{ext}"))
        }
        _ => (name, String::new()),
    };
    let chars = MAX_FILE_NAME_CHARS - suffix.chars().count() - ext.chars().count();
    let bytes = MAX_FILE_NAME_BYTES - suffix.len() - ext.len();
    let stem = match start_within(stem, chars, bytes) {
        "" => "file",
        stem => stem,
    };
    format!("{stem}{suffix}{ext}")
}

/// Strips directory prefixes, invalid/control/bidi characters, trailing dots or
/// spaces, Windows reserved device names, and deduplicates within one message.
pub(super) fn sanitize_peer_filename(raw: &str, used_lower: &mut HashSet<String>) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = leaf
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            ch if is_hidden_or_bidi(ch) => '-',
            ch => ch,
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    let mut base = if trimmed.is_empty() || matches!(trimmed, "." | "..") {
        "file".to_owned()
    } else {
        fit_filename(trimmed, "")
    };
    if is_windows_reserved_name(&base) {
        base = fit_filename(&format!("_{base}"), "");
    }
    let mut candidate = base.clone();
    let mut index = 2usize;
    // Windows and macOS ignore the case of every letter, not only of a to z.
    while !used_lower.insert(candidate.to_lowercase()) {
        candidate = fit_filename(&base, &format!("-{index}"));
        index += 1;
    }
    candidate
}

pub(super) fn has_forbidden_path_prefix(path: &Path) -> bool {
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::UNC(_, _)
                | Prefix::VerbatimUNC(_, _)
                | Prefix::DeviceNS(_)
                | Prefix::Verbatim(_)
                | Prefix::VerbatimDisk(_) => return true,
                Prefix::Disk(_) => {}
            },
            Component::ParentDir => return true,
            _ => {}
        }
    }
    false
}

fn has_forbidden_raw_prefix(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with("\\\\") || trimmed.starts_with("//") || trimmed.starts_with("\\??\\")
}

fn is_secret_filename(name: &str) -> bool {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = leaf.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with(".env")
        || lower.contains(".env.")
        || matches!(
            lower.as_str(),
            "netrc" | "_netrc" | "git-credentials" | ".git-credentials" | ".npmrc" | ".pypirc"
        )
    {
        return true;
    }
    is_secret(Path::new(leaf))
}

/// Checks whether a filename or local source path looks like a secret.
/// When `strip_root` is provided (e.g. canonical temp or Alera's upload folder),
/// only components beneath that root are inspected so Windows `AppData` does not
/// falsely reject screenshots or mobile uploads.
pub(super) fn is_secret_peer_file(
    raw_name: &str,
    source_path: Option<&Path>,
    strip_root: Option<&Path>,
) -> bool {
    if is_secret_filename(raw_name) {
        return true;
    }
    let Some(path) = source_path else {
        return false;
    };
    let checked = strip_root
        .and_then(|root| path.strip_prefix(root).ok())
        .unwrap_or(path);
    if is_secret(checked) {
        return true;
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if is_secret_filename(name) {
            return true;
        }
    }
    false
}

pub(super) fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Verifies every component beneath `base` (starting at `path` relative to
/// `base`) is a plain non-symlink, non-reparse directory or file.
pub(super) fn components_below_are_plain(base: &Path, target: &Path) -> bool {
    let Ok(relative) = target.strip_prefix(base) else {
        return false;
    };
    let mut current = base.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(part) => {
                current.push(part);
                let Ok(meta) = fs::symlink_metadata(&current) else {
                    return false;
                };
                if is_reparse_or_symlink(&meta) {
                    return false;
                }
            }
            Component::CurDir => {}
            _ => return false,
        }
    }
    true
}

fn open_read_no_follow(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options.open(path)
}

fn open_write_no_follow(path: &Path, create: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create(create)
        .truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options.open(path)
}

fn canonical_root(runtime_dir: &Path, create: bool) -> Result<PathBuf, &'static str> {
    if create {
        prepare_private_runtime_directory(runtime_dir).map_err(|_| "storage_unavailable")?;
    }
    let runtime = dunce::canonicalize(runtime_dir).map_err(|_| "storage_unavailable")?;
    let root = runtime.join(PEER_FILES_DIR_NAME);
    if let Ok(meta) = fs::symlink_metadata(&root) {
        if is_reparse_or_symlink(&meta) || !meta.is_dir() {
            return Err("invalid_storage_path");
        }
    } else if create {
        fs::create_dir(&root).map_err(|_| "storage_unavailable")?;
        let meta = fs::symlink_metadata(&root).map_err(|_| "storage_unavailable")?;
        if is_reparse_or_symlink(&meta) || !meta.is_dir() {
            return Err("invalid_storage_path");
        }
    } else {
        return Ok(root);
    }
    let canonical = dunce::canonicalize(&root).map_err(|_| "storage_unavailable")?;
    if !canonical.starts_with(&runtime) {
        return Err("invalid_storage_path");
    }
    Ok(canonical)
}

fn ensure_plain_child_dir(
    root: &Path,
    parent: &Path,
    child: &str,
) -> Result<PathBuf, &'static str> {
    if !is_canonical_uuid(child) {
        return Err("invalid_request");
    }
    let next = parent.join(child);
    if let Ok(meta) = fs::symlink_metadata(&next) {
        if is_reparse_or_symlink(&meta) || !meta.is_dir() {
            return Err("invalid_storage_path");
        }
    } else {
        fs::create_dir(&next).map_err(|_| "storage_unavailable")?;
        let meta = fs::symlink_metadata(&next).map_err(|_| "storage_unavailable")?;
        if is_reparse_or_symlink(&meta) || !meta.is_dir() {
            return Err("invalid_storage_path");
        }
    }
    let canonical = dunce::canonicalize(&next).map_err(|_| "storage_unavailable")?;
    if !canonical.starts_with(root) || !components_below_are_plain(root, &canonical) {
        return Err("invalid_storage_path");
    }
    Ok(canonical)
}

pub(super) fn peer_message_dir(
    runtime_dir: &Path,
    assignment_id: &str,
    message_id: &str,
    create: bool,
) -> Result<(PathBuf, PathBuf), &'static str> {
    if !is_canonical_uuid(assignment_id) || !is_canonical_uuid(message_id) {
        return Err("invalid_request");
    }
    let root = canonical_root(runtime_dir, create)?;
    if !create {
        let dir = root.join(assignment_id).join(message_id);
        return Ok((root, dir));
    }
    let assignment_dir = ensure_plain_child_dir(&root, &root, assignment_id)?;
    let message_dir = ensure_plain_child_dir(&root, &assignment_dir, message_id)?;
    Ok((root, message_dir))
}

/// Computes the exact path where a finalized file will live on B, strictly
/// under `peer-files/<assignmentId>/<messageId>/`, without touching disk.
pub(super) fn simulated_peer_file_path(
    runtime_dir: &Path,
    assignment_id: &str,
    message_id: &str,
    safe_name: &str,
) -> PathBuf {
    runtime_dir
        .join(PEER_FILES_DIR_NAME)
        .join(assignment_id)
        .join(message_id)
        .join(safe_name)
}

pub(super) fn image_extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    IMAGE_EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

fn verify_sha256_and_magic(
    file: &mut File,
    expected_sha256: &str,
    safe_name: &str,
) -> Result<bool, &'static str> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| "storage_unavailable")?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUFFER_BYTES];
    let mut header = Vec::with_capacity(12);
    loop {
        let read = file.read(&mut buf).map_err(|_| "storage_unavailable")?;
        if read == 0 {
            break;
        }
        if header.len() < 12 {
            let need = 12 - header.len();
            header.extend_from_slice(&buf[..read.min(need)]);
        }
        hasher.update(&buf[..read]);
    }
    let actual = hex::encode(hasher.finalize());
    if actual != expected_sha256 {
        return Err("hash_mismatch");
    }
    let is_image =
        image_extension(Path::new(safe_name)).is_some_and(|ext| matches_image_magic(&ext, &header));
    Ok(is_image)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChunkWriteOutcome {
    pub(super) received_bytes: u64,
    pub(super) ready: bool,
    pub(super) is_image: bool,
    pub(super) abs_path: Option<PathBuf>,
}

pub(super) struct IncomingChunk<'a> {
    pub(super) runtime_dir: &'a Path,
    pub(super) assignment_id: &'a str,
    pub(super) message_id: &'a str,
    pub(super) file_id: &'a str,
    pub(super) safe_name: &'a str,
    pub(super) expected_size: u64,
    pub(super) expected_sha256: &'a str,
    pub(super) db_received: u64,
    pub(super) offset: u64,
    pub(super) bytes: &'a [u8],
}

/// Begins with a dot, which `sanitize_peer_filename` never leaves at the front,
/// so no name another computer chooses can be that of an unfinished file.
fn part_name(file_id: &str) -> String {
    format!(".{file_id}.part")
}

/// What was received is gone, so the file has to be sent from its beginning.
pub(super) const PART_LOST: &str = "part_lost";

/// The file got its name, but the Host ended or stopped waiting for the disk
/// before that was stored.
fn already_finished(
    root: &Path,
    path: PathBuf,
    chunk: &IncomingChunk<'_>,
) -> Result<ChunkWriteOutcome, &'static str> {
    let mut file = open_read_no_follow(&path).map_err(|_| "storage_unavailable")?;
    let meta = file.metadata().map_err(|_| "storage_unavailable")?;
    if is_reparse_or_symlink(&meta)
        || !meta.is_file()
        || meta.len() != chunk.expected_size
        || !components_below_are_plain(root, &path)
    {
        return Err("invalid_storage_path");
    }
    let is_image = verify_sha256_and_magic(&mut file, chunk.expected_sha256, chunk.safe_name)
        .map_err(|_| "invalid_storage_path")?;
    Ok(ChunkWriteOutcome {
        received_bytes: chunk.expected_size,
        ready: true,
        is_image,
        abs_path: Some(path),
    })
}

/// Appends one chunk inside `peer-files/<assignmentId>/<messageId>/.<fileId>.part`
/// without following symlinks or reparse points. When the final byte arrives,
/// verifies SHA-256 and image magic bytes before moving the file to `safe_name`.
pub(super) fn write_peer_chunk_and_maybe_finalize(
    chunk: IncomingChunk<'_>,
) -> Result<ChunkWriteOutcome, &'static str> {
    if !is_canonical_uuid(chunk.file_id) || !is_sha256_hex(chunk.expected_sha256) {
        return Err("invalid_request");
    }
    if chunk.bytes.is_empty() || chunk.bytes.len() > PEER_FILE_CHUNK_BYTES {
        return Err("invalid_request");
    }
    if chunk.expected_size == 0 || chunk.expected_size > PEER_FILE_MAX_BYTES {
        return Err("file_too_large");
    }
    let end = chunk
        .offset
        .checked_add(chunk.bytes.len() as u64)
        .ok_or("invalid_request")?;
    if end > chunk.expected_size {
        return Err("file_too_large");
    }
    // Reject any separator or traversal even if called directly.
    if chunk.safe_name.is_empty()
        || chunk.safe_name.contains(['/', '\\', ':', '\0'])
        || matches!(chunk.safe_name, "." | "..")
    {
        return Err("invalid_request");
    }
    let (root, message_dir) = peer_message_dir(
        chunk.runtime_dir,
        chunk.assignment_id,
        chunk.message_id,
        true,
    )?;
    let part_path = message_dir.join(part_name(chunk.file_id));
    let final_path = message_dir.join(chunk.safe_name);
    if part_path.parent() != Some(message_dir.as_path())
        || final_path.parent() != Some(message_dir.as_path())
    {
        return Err("invalid_storage_path");
    }
    // Refuse if either path already exists as a symlink or reparse point.
    for candidate in [&part_path, &final_path] {
        if let Ok(meta) = fs::symlink_metadata(candidate) {
            if is_reparse_or_symlink(&meta) || !meta.is_file() {
                return Err("invalid_storage_path");
            }
        }
    }
    if chunk.offset > chunk.db_received {
        return Err("offset_mismatch");
    }
    let before = fs::symlink_metadata(&part_path).ok();
    let before_id = before.as_ref().and_then(|_| identity_at(&part_path));
    let create = before.is_none();
    if create && fs::symlink_metadata(&final_path).is_ok() {
        return already_finished(&root, final_path, &chunk);
    }
    // The database may be ahead of a disk that lost its last writes.
    if before.as_ref().map_or(0, fs::Metadata::len) < chunk.db_received {
        return Err(PART_LOST);
    }
    let mut file = open_write_no_follow(&part_path, create).map_err(|_| "storage_unavailable")?;
    let after = file.metadata().map_err(|_| "storage_unavailable")?;
    if is_reparse_or_symlink(&after) || !after.is_file() {
        return Err("invalid_storage_path");
    }
    if before.is_some() && (before_id.is_none() || before_id != identity(&file)) {
        return Err("invalid_storage_path");
    }
    let canonical_part = dunce::canonicalize(&part_path).map_err(|_| "storage_unavailable")?;
    if !canonical_part.starts_with(&root) || !components_below_are_plain(&root, &canonical_part) {
        return Err("invalid_storage_path");
    }

    // Duplicate retry of already-committed bytes: verify the bytes match.
    if chunk.offset < chunk.db_received {
        if end != chunk.db_received {
            return Err("offset_mismatch");
        }
        file.seek(SeekFrom::Start(chunk.offset))
            .map_err(|_| "storage_unavailable")?;
        let mut existing = vec![0u8; chunk.bytes.len()];
        file.read_exact(&mut existing)
            .map_err(|_| "storage_unavailable")?;
        if existing != chunk.bytes {
            return Err("offset_mismatch");
        }
        return Ok(ChunkWriteOutcome {
            received_bytes: chunk.db_received,
            ready: false,
            is_image: false,
            abs_path: None,
        });
    }

    // Crash recovery: truncate trailing unrecorded bytes before writing offset.
    if after.len() != chunk.offset {
        file.set_len(chunk.offset)
            .map_err(|_| "storage_unavailable")?;
    }
    file.seek(SeekFrom::Start(chunk.offset))
        .map_err(|_| "storage_unavailable")?;
    file.write_all(chunk.bytes)
        .map_err(|_| "storage_unavailable")?;
    file.flush().map_err(|_| "storage_unavailable")?;

    if end < chunk.expected_size {
        return Ok(ChunkWriteOutcome {
            received_bytes: end,
            ready: false,
            is_image: false,
            abs_path: None,
        });
    }

    let verified = verify_sha256_and_magic(&mut file, chunk.expected_sha256, chunk.safe_name);
    drop(file);
    let is_image = match verified {
        Ok(is_image) => is_image,
        Err(code) => {
            let _ = remove_plain_file(&root, &part_path);
            return Err(code);
        }
    };
    if fs::symlink_metadata(&final_path).is_ok() {
        let _ = remove_plain_file(&root, &part_path);
        return Err("invalid_storage_path");
    }
    fs::rename(&part_path, &final_path).map_err(|_| "storage_unavailable")?;
    let canonical_final = dunce::canonicalize(&final_path).map_err(|_| "storage_unavailable")?;
    if !canonical_final.starts_with(&root) || !components_below_are_plain(&root, &canonical_final) {
        let _ = remove_plain_file(&root, &final_path);
        return Err("invalid_storage_path");
    }
    Ok(ChunkWriteOutcome {
        received_bytes: end,
        ready: true,
        is_image,
        abs_path: Some(canonical_final),
    })
}

fn remove_plain_file(root: &Path, path: &Path) -> io::Result<()> {
    if !path.starts_with(root) || !components_below_are_plain(root, path) {
        return Ok(());
    }
    let meta = fs::symlink_metadata(path)?;
    if !is_reparse_or_symlink(&meta) && meta.is_file() {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Removes one `.part` file strictly inside `peer-files`.
pub(super) fn remove_peer_part_file(
    runtime_dir: &Path,
    assignment_id: &str,
    message_id: &str,
    file_id: &str,
) {
    if !is_canonical_uuid(file_id) {
        return;
    }
    if let Ok((root, dir)) = peer_message_dir(runtime_dir, assignment_id, message_id, false) {
        let part = dir.join(part_name(file_id));
        let _ = remove_plain_file(&root, &part);
    }
}

/// Deletes `peer-files/<assignmentId>` without following symlinks or junctions.
pub(super) fn delete_peer_assignment_dir(runtime_dir: &Path, assignment_id: &str) {
    if !is_canonical_uuid(assignment_id) {
        return;
    }
    let Ok(root) = canonical_root(runtime_dir, false) else {
        return;
    };
    let target = root.join(assignment_id);
    remove_plain_tree(&root, &target);
}

/// Only the files of one message. The others of the work are still read.
pub(super) fn delete_peer_message_dir(runtime_dir: &Path, assignment_id: &str, message_id: &str) {
    if !is_canonical_uuid(assignment_id) || !is_canonical_uuid(message_id) {
        return;
    }
    let Ok(root) = canonical_root(runtime_dir, false) else {
        return;
    };
    remove_plain_tree(&root, &root.join(assignment_id).join(message_id));
}

fn remove_plain_tree(root: &Path, target: &Path) {
    if !target.starts_with(root) || target == root {
        return;
    }
    let Ok(meta) = fs::symlink_metadata(target) else {
        return;
    };
    if is_reparse_or_symlink(&meta) {
        // Never follow symlinks or junctions into another directory.
        return;
    }
    if meta.is_file() {
        let _ = fs::remove_file(target);
        return;
    }
    if meta.is_dir() {
        if let Ok(entries) = fs::read_dir(target) {
            for entry in entries.flatten() {
                remove_plain_tree(root, &entry.path());
            }
        }
        let _ = fs::remove_dir(target);
    }
}

/// Deletes stale directories under `peer-files` that are no longer referenced
/// by active or retained `peerIncomingFiles` rows.
pub(super) fn cleanup_orphan_peer_dirs(runtime_dir: &Path, live_assignments: &HashSet<String>) {
    let Ok(root) = canonical_root(runtime_dir, false) else {
        return;
    };
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !live_assignments.contains(name) {
            remove_plain_tree(&root, &entry.path());
        }
    }
}

/// Metadata validated on sender A before queueing or streaming a file to B.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PreparedOutgoingFile {
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) size: u64,
    pub(super) sha256: String,
    pub(super) is_image: bool,
}

fn open_verified_outgoing_file(
    raw_name: &str,
    path: &Path,
    strip_root: Option<&Path>,
) -> Result<(File, u64, PathBuf), &'static str> {
    if has_forbidden_raw_prefix(&path.to_string_lossy()) || has_forbidden_path_prefix(path) {
        return Err("invalid_path");
    }
    if let Some(root) = strip_root {
        let canonical_path = dunce::canonicalize(path).map_err(|_| "file_missing")?;
        let canonical_root = dunce::canonicalize(root).map_err(|_| "file_missing")?;
        if !canonical_path.starts_with(&canonical_root)
            || !components_below_are_plain(&canonical_root, &canonical_path)
        {
            return Err("invalid_path");
        }
        if is_secret_peer_file(raw_name, Some(&canonical_path), Some(&canonical_root)) {
            return Err("secret_file");
        }
        let before = fs::symlink_metadata(&canonical_path).map_err(|_| "file_missing")?;
        if is_reparse_or_symlink(&before) || !before.is_file() {
            return Err("invalid_path");
        }
        let file = open_read_no_follow(&canonical_path).map_err(|_| "file_missing")?;
        // A folder above it may have become a link since it was checked.
        if !lies_at(&file, &canonical_path) || identity(&file) != identity_at(&canonical_path) {
            return Err("invalid_path");
        }
        let after = file.metadata().map_err(|_| "file_missing")?;
        if is_reparse_or_symlink(&after) || !after.is_file() {
            return Err("invalid_path");
        }
        return Ok((file, after.len(), canonical_path));
    }
    if is_secret_filename(raw_name) {
        return Err("secret_file");
    }
    let before = fs::symlink_metadata(path).map_err(|_| "file_missing")?;
    if is_reparse_or_symlink(&before) || !before.is_file() {
        return Err("invalid_path");
    }
    let canonical = dunce::canonicalize(path).map_err(|_| "file_missing")?;
    let temp_root = dunce::canonicalize(std::env::temp_dir()).ok();
    if has_forbidden_path_prefix(&canonical)
        || is_secret_peer_file(raw_name, Some(&canonical), temp_root.as_deref())
    {
        return Err("secret_file");
    }
    let file = open_read_no_follow(&canonical).map_err(|_| "file_missing")?;
    // A folder above it may have become a link since it was checked.
    if !lies_at(&file, &canonical) || identity(&file) != identity_at(&canonical) {
        return Err("invalid_path");
    }
    let after = file.metadata().map_err(|_| "file_missing")?;
    if is_reparse_or_symlink(&after) || !after.is_file() {
        return Err("invalid_path");
    }
    Ok((file, after.len(), canonical))
}

/// The whole of a file that would be sent, checked like every part of it.
pub(super) fn read_verified_file(
    raw_name: &str,
    path: &Path,
    strip_root: Option<&Path>,
) -> Result<Vec<u8>, &'static str> {
    let (file, _, now) = open_verified_outgoing_file(raw_name, path, strip_root)?;
    if now != path {
        return Err("file_changed");
    }
    let mut content = Vec::new();
    file.take(PEER_FILE_MAX_BYTES + 1)
        .read_to_end(&mut content)
        .map_err(|_| "read_failed")?;
    if content.len() as u64 > PEER_FILE_MAX_BYTES {
        return Err("file_too_large");
    }
    Ok(content)
}

/// Validates and hashes one outgoing file on A (no symlinks/reparse points,
/// no UNC/device paths, secret-file check, size limit, SHA-256).
pub(super) fn prepare_outgoing_peer_file(
    raw_name: &str,
    path: &Path,
    strip_root: Option<&Path>,
) -> Result<PreparedOutgoingFile, &'static str> {
    let (mut file, size, canonical) = open_verified_outgoing_file(raw_name, path, strip_root)?;
    if size == 0 {
        return Err("empty_file");
    }
    if size > PEER_FILE_MAX_BYTES {
        return Err("file_too_large");
    }
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUFFER_BYTES];
    let mut header = Vec::with_capacity(12);
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buf).map_err(|_| "read_failed")?;
        if read == 0 {
            break;
        }
        if header.len() < 12 {
            let need = 12 - header.len();
            header.extend_from_slice(&buf[..read.min(need)]);
        }
        total = total.saturating_add(read as u64);
        if total > PEER_FILE_MAX_BYTES {
            return Err("file_too_large");
        }
        hasher.update(&buf[..read]);
    }
    if total != size || total == 0 {
        return Err("file_changed");
    }
    let mut used = HashSet::new();
    let safe_name = sanitize_peer_filename(raw_name, &mut used);
    let is_image = image_extension(Path::new(&safe_name))
        .is_some_and(|ext| matches_image_magic(&ext, &header));
    Ok(PreparedOutgoingFile {
        name: safe_name,
        path: canonical,
        size: total,
        sha256: hex::encode(hasher.finalize()),
        is_image,
    })
}

/// Reads one chunk from a verified outgoing file on A after re-checking
/// secrets, symlink/reparse safety, and unchanged total file size.
pub(super) fn read_outgoing_peer_chunk(
    raw_name: &str,
    path: &Path,
    strip_root: Option<&Path>,
    expected_size: u64,
    offset: u64,
) -> Result<Vec<u8>, &'static str> {
    if offset >= expected_size {
        return Err("invalid_request");
    }
    let (mut file, size, now) = open_verified_outgoing_file(raw_name, path, strip_root)?;
    // `path` is where it truly lay when it was hashed. A folder above it that
    // is a link by now leads somewhere else.
    if size != expected_size || now != path {
        return Err("file_changed");
    }
    let len = (expected_size - offset).min(OUTGOING_CHUNK_BYTES as u64) as usize;
    let mut data = vec![0u8; len];
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| "read_failed")?;
    file.read_exact(&mut data).map_err(|_| "file_changed")?;
    Ok(data)
}

#[cfg(test)]
#[path = "peer_files_tests.rs"]
mod tests;
