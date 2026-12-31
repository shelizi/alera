//! Copies images named in Agent reports into message attachments so phone and
//! web chats can show them through opaque attachment references without ever
//! opening arbitrary paths or keeping live links to the source folder.
use super::room_mentioned_files::{bare, candidates, is_secret, MAX_TEXT};
use super::ServerActor;
use alera_core::runtime::{
    comparable_source_path, prepare_private_runtime_directory, RoomAttachment, RoomAuthor,
};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::Duration;
use url::Url;

pub(super) const REPORT_PICTURES_DIR: &str = "report-pictures";
pub(super) const MAX_REPORT_PICTURE_BYTES: u64 = 5 * 1024 * 1024;
pub(super) const MAX_REPORT_PICTURES_PER_MESSAGE: usize = 6;
/// Messages stay for good, and so do their pictures. Beyond this the text of a
/// report still names them.
pub(super) const MAX_REPORT_PICTURES_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const COPY_TIMEOUT: Duration = Duration::from_millis(1500);
const MAX_CANDIDATES_TRIED: usize = 60;
const PICTURE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

#[derive(Clone, Debug)]
pub(super) struct ExtractedImage {
    pub(super) path: PathBuf,
    /// What the same words mean when nothing is at `path`: Chinese text may
    /// stand right in front of an absolute path.
    pub(super) otherwise: Option<PathBuf>,
    pub(super) raw_sources: Vec<String>,
}

fn bounded_text(text: &str) -> &str {
    let mut end = text.len().min(MAX_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or_default()
}

fn image_extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    PICTURE_EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

/// Checks real file header bytes and verifies they match the extension.
/// SVG and other active document types are intentionally excluded.
pub(super) fn matches_image_magic(extension: &str, header: &[u8]) -> bool {
    match extension {
        "png" => header.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => header.starts_with(b"\xff\xd8\xff"),
        "gif" => header.starts_with(b"GIF87a") || header.starts_with(b"GIF89a"),
        "webp" => header.len() >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WEBP",
        "bmp" => header.starts_with(b"BM"),
        _ => false,
    }
}

fn safe_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    let skip = trimmed.chars().count().saturating_sub(80);
    let kept: String = trimmed.chars().skip(skip).collect();
    if kept.is_empty() {
        "image.png".into()
    } else {
        kept
    }
}

fn has_forbidden_raw_prefix(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with("\\\\") || trimmed.starts_with("//")
}

fn has_forbidden_path_prefix(path: &Path) -> bool {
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

fn starts_with_file_scheme(raw: &str) -> bool {
    raw.get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"))
}

fn parse_local_file_url(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.len() < 8 || !starts_with_file_scheme(trimmed) {
        return None;
    }
    let normalized = if trimmed.contains(' ') {
        trimmed.replace(' ', "%20")
    } else {
        trimmed.to_owned()
    };
    let parsed = Url::parse(&normalized).ok()?;
    if parsed.scheme() != "file" {
        return None;
    }
    // Reject remote hosts such as file://server/share/shot.png.
    match parsed.host_str() {
        None | Some("") => {}
        Some(host) if host.eq_ignore_ascii_case("localhost") => {}
        Some(_) => return None,
    }
    let path = parsed.to_file_path().ok()?;
    (!has_forbidden_path_prefix(&path)).then_some(path)
}

fn extract_markdown_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        let Some(after_bang) = rest.get(start + 2..) else {
            break;
        };
        let Some(close_alt) = after_bang.find("](") else {
            rest = after_bang;
            continue;
        };
        let Some(after_open) = after_bang.get(close_alt + 2..) else {
            break;
        };
        let trimmed = after_open.trim_start();
        let target = if let Some(inner) = trimmed.strip_prefix('<') {
            inner
                .split_once('>')
                .map(|(path, _)| path.trim().to_owned())
        } else {
            // Stop at an optional title or the matching closing parenthesis.
            let mut depth = 0usize;
            let mut end = trimmed.len();
            for (idx, ch) in trimmed.char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' if depth == 0 => {
                        end = idx;
                        break;
                    }
                    ')' => depth -= 1,
                    _ => {}
                }
            }
            let body = trimmed.get(..end).unwrap_or_default().trim();
            let stripped = match body.rfind(['"', '\'']) {
                Some(_) => {
                    let quote_pos = body.find(" \"").or_else(|| body.find(" '"));
                    quote_pos
                        .and_then(|pos| body.get(..pos))
                        .map_or(body, str::trim)
                }
                None => body,
            };
            (!stripped.is_empty()).then(|| stripped.to_owned())
        };
        if let Some(target) = target {
            targets.push(target);
        }
        rest = after_open;
    }
    targets
}

fn extract_inline_file_urls(text: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let lower = text.to_ascii_lowercase();
    let delimiters = |c: char| {
        c.is_whitespace() || "`\"'<>()[]{}|*?「」『』（），。；、！？：【】《》".contains(c)
    };
    let mut offset = 0usize;
    while let Some(rel) = lower.get(offset..).and_then(|slice| slice.find("file://")) {
        let start = offset + rel;
        let Some(tail) = text.get(start..) else {
            break;
        };
        let len = tail.find(delimiters).unwrap_or(tail.len());
        if let Some(raw_piece) = tail.get(..len) {
            let piece = bare(raw_piece);
            if !piece.is_empty() {
                urls.push(piece.to_owned());
            }
        }
        offset = start + len.max(7);
        while offset < text.len() && !text.is_char_boundary(offset) {
            offset += 1;
        }
    }
    urls
}

fn resolve_candidate(raw: &str, workspace_folder: Option<&Path>) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 1024 || trimmed.chars().any(char::is_control) {
        return None;
    }
    if starts_with_file_scheme(trimmed) {
        return parse_local_file_url(trimmed);
    }
    if has_forbidden_raw_prefix(trimmed) || trimmed.contains("://") {
        return None;
    }
    let clean = bare(trimmed);
    if clean.len() < 4 || has_forbidden_raw_prefix(clean) {
        return None;
    }
    let path = Path::new(clean);
    if has_forbidden_path_prefix(path) {
        return None;
    }
    if path.is_absolute() {
        return Some(path.to_owned());
    }
    let within = path
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    let has_sep = clean.contains(['/', '\\']);
    if within && has_sep && path.extension().is_some() {
        return workspace_folder.map(|folder| folder.join(path));
    }
    None
}

/// Extracts deduplicated local image candidates mentioned in an Agent report.
pub(super) fn extract_report_images(
    text: &str,
    workspace_folder: Option<&Path>,
) -> Vec<ExtractedImage> {
    let text = bounded_text(text);
    let mut raw_candidates = Vec::new();
    raw_candidates.extend(extract_markdown_targets(text));
    raw_candidates.extend(extract_inline_file_urls(text));
    raw_candidates.extend(
        candidates(text)
            .into_iter()
            .filter(|candidate| !candidate.trim_start().starts_with("![")),
    );

    let mut seen: HashSet<String> = HashSet::new();
    let mut results: Vec<ExtractedImage> = Vec::new();
    // How each result was written.
    let mut written: Vec<String> = Vec::new();
    for raw in raw_candidates {
        let Some(path) = resolve_candidate(&raw, workspace_folder) else {
            continue;
        };
        if image_extension(&path).is_none() {
            continue;
        }
        let path_text = path.to_string_lossy().into_owned();
        let key = comparable_source_path(&path_text);
        if !seen.insert(key.clone()) {
            continue;
        }
        let trimmed_raw = bare(raw.trim());
        // `candidates` also offers the part of a word that looks absolute, such
        // as `/a.png` of `測試圖/a.png`. That is no second picture.
        let whole = written.iter().position(|whole| {
            whole
                .strip_suffix(trimmed_raw)
                .and_then(|before| before.chars().next_back())
                .is_some_and(|c| !c.is_ascii())
        });
        if let Some(whole) = whole.filter(|_| Path::new(trimmed_raw).is_absolute()) {
            let relative = !starts_with_file_scheme(&written[whole])
                && !Path::new(&written[whole]).is_absolute();
            if relative {
                results[whole].otherwise.get_or_insert(path);
            }
            continue;
        }
        let mut raw_sources = vec![key];
        let raw_key = comparable_source_path(trimmed_raw);
        if !raw_key.is_empty() && !raw_sources.contains(&raw_key) {
            raw_sources.push(raw_key);
        }
        written.push(trimmed_raw.to_owned());
        results.push(ExtractedImage {
            path,
            otherwise: None,
            raw_sources,
        });
        if results.len() >= MAX_CANDIDATES_TRIED {
            break;
        }
    }
    results
}

fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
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

fn ancestors_are_plain(path: &Path) -> bool {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        if matches!(component, Component::Prefix(_) | Component::RootDir) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&current) else {
            return false;
        };
        if is_reparse_or_symlink(&meta) {
            return false;
        }
    }
    true
}

fn open_leaf_no_follow(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

#[cfg(unix)]
fn same_file(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    before.dev() == after.dev() && before.ino() == after.ino()
}

#[cfg(not(unix))]
fn same_file(_before: &fs::Metadata, _after: &fs::Metadata) -> bool {
    true
}

fn is_secret_outside_temp(path: &Path) -> bool {
    // Windows temp directories live under AppData\Local\Temp, so check secret
    // rules against the path relative to temp when the file resides there.
    let temp = dunce::canonicalize(std::env::temp_dir()).ok();
    let checked = temp
        .as_deref()
        .and_then(|root| path.strip_prefix(root).ok())
        .unwrap_or(path);
    is_secret(checked)
}

/// Opens a regular local image without following symlinks, junctions, or
/// network paths, and confirms its real header bytes match its extension.
pub(super) fn open_verified_image(
    path: &Path,
    max_bytes: u64,
) -> Option<(File, u64, String, PathBuf)> {
    if has_forbidden_path_prefix(path) || is_secret_outside_temp(path) {
        return None;
    }
    let ext = image_extension(path)?;
    if !ancestors_are_plain(path) {
        return None;
    }
    let before = fs::symlink_metadata(path).ok()?;
    if is_reparse_or_symlink(&before) || !before.is_file() {
        return None;
    }
    let mut file = open_leaf_no_follow(path).ok()?;
    let after = file.metadata().ok()?;
    if is_reparse_or_symlink(&after) || !after.is_file() || !same_file(&before, &after) {
        return None;
    }
    let size = after.len();
    if size == 0 || size > max_bytes {
        return None;
    }
    let canonical = dunce::canonicalize(path).ok()?;
    if has_forbidden_path_prefix(&canonical) || is_secret_outside_temp(&canonical) {
        return None;
    }
    let mut header = [0u8; 12];
    let mut filled = 0usize;
    while filled < header.len() {
        match file.read(&mut header[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(_) => return None,
        }
    }
    if !matches_image_magic(&ext, &header[..filled]) {
        return None;
    }
    let name = safe_filename(path.file_name()?.to_str()?);
    // Rewind so callers copy from byte 0.
    use io::Seek;
    file.seek(io::SeekFrom::Start(0)).ok()?;
    Some((file, size, name, canonical))
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if is_reparse_or_symlink(&meta) {
            continue;
        }
        if meta.is_dir() {
            total = total.saturating_add(dir_size(&entry.path()));
        } else if meta.is_file() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

fn copy_capped(mut src: File, dst: &Path, max_bytes: u64) -> Option<u64> {
    let mut out = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dst)
        .ok()?;
    let mut limited = (&mut src).take(max_bytes + 1);
    let copied = match io::copy(&mut limited, &mut out) {
        Ok(bytes) => bytes,
        Err(_) => {
            drop(out);
            let _ = fs::remove_file(dst);
            return None;
        }
    };
    drop(out);
    if copied == 0 || copied > max_bytes {
        let _ = fs::remove_file(dst);
        return None;
    }
    Some(copied)
}

pub(super) struct CopyLimits {
    pub(super) max_bytes: u64,
    pub(super) max_per_message: usize,
    pub(super) max_total_bytes: u64,
}

impl Default for CopyLimits {
    fn default() -> Self {
        Self {
            max_bytes: MAX_REPORT_PICTURE_BYTES,
            max_per_message: MAX_REPORT_PICTURES_PER_MESSAGE,
            max_total_bytes: MAX_REPORT_PICTURES_TOTAL_BYTES,
        }
    }
}

pub(super) fn copy_report_images(
    runtime_dir: &Path,
    message_id: &str,
    candidates: Vec<ExtractedImage>,
    already_attached: usize,
    already_sources: HashSet<String>,
    limits: CopyLimits,
) -> Vec<(RoomAttachment, Vec<String>)> {
    if candidates.is_empty() || already_attached >= limits.max_per_message {
        return Vec::new();
    }
    if uuid::Uuid::parse_str(message_id).is_err() {
        return Vec::new();
    }
    let root = runtime_dir.join(REPORT_PICTURES_DIR);
    let mut total_bytes = dir_size(&root);
    let message_dir = root.join(message_id);
    let mut copied = Vec::new();
    let mut seen_sources = already_sources;
    let remaining_slots = limits.max_per_message.saturating_sub(already_attached);
    for candidate in candidates {
        if copied.len() >= remaining_slots {
            break;
        }
        if candidate
            .raw_sources
            .iter()
            .any(|source| seen_sources.contains(source))
        {
            continue;
        }
        let Some((file, size, name, canonical)) =
            open_verified_image(&candidate.path, limits.max_bytes).or_else(|| {
                let path = candidate.otherwise.as_deref()?;
                open_verified_image(path, limits.max_bytes)
            })
        else {
            continue;
        };
        let canonical_key = comparable_source_path(&canonical.to_string_lossy());
        if seen_sources.contains(&canonical_key) {
            continue;
        }
        let remaining_total = limits.max_total_bytes.saturating_sub(total_bytes);
        if size > remaining_total {
            continue;
        }
        if prepare_private_runtime_directory(&root).is_err()
            || fs::create_dir_all(&message_dir).is_err()
        {
            break;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let target = message_dir.join(format!("{id}-{name}"));
        let Some(written) = copy_capped(file, &target, limits.max_bytes.min(remaining_total))
        else {
            continue;
        };
        total_bytes = total_bytes.saturating_add(written);
        let mut sources = candidate.raw_sources;
        if !sources.contains(&canonical_key) {
            sources.push(canonical_key);
        }
        for source in &sources {
            seen_sources.insert(source.clone());
        }
        copied.push((
            RoomAttachment {
                id: Some(id),
                name,
                path: target.to_string_lossy().into_owned(),
                image: true,
                deleted: false,
            },
            sources,
        ));
    }
    copied
}

pub(super) fn list_picture_dirs(runtime_dir: &Path) -> Vec<String> {
    let root = runtime_dir.join(REPORT_PICTURES_DIR);
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let meta = fs::symlink_metadata(entry.path()).ok()?;
            if !meta.is_dir() || is_reparse_or_symlink(&meta) {
                return None;
            }
            entry.file_name().to_str().map(str::to_owned)
        })
        .collect()
}

pub(super) fn remove_orphan_picture_dirs(
    runtime_dir: &Path,
    all_dirs: &[String],
    live: &HashSet<String>,
) {
    let root = runtime_dir.join(REPORT_PICTURES_DIR);
    for dir_name in all_dirs {
        if live.contains(dir_name) {
            continue;
        }
        let target = root.join(dir_name);
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if !is_reparse_or_symlink(&meta) && meta.is_dir() {
                let _ = fs::remove_dir_all(&target);
            }
        }
    }
}

impl ServerActor {
    /// Copies local images mentioned in a Bot or Worker message into that
    /// message's attachments. Failures are logged and never block delivery.
    pub(super) async fn attach_report_pictures(&self, message_id: &str) -> bool {
        let result = self.attach_report_pictures_inner(message_id).await;
        match result {
            Ok(attached) => attached,
            Err(error) => {
                tracing::warn!(%error, message_id, "failed to attach report pictures");
                false
            }
        }
    }

    async fn attach_report_pictures_inner(&self, message_id: &str) -> anyhow::Result<bool> {
        let Some(message) = self.runtime_store.room_message(message_id).await? else {
            return Ok(false);
        };
        // Never process paths typed by the user.
        if message.author == RoomAuthor::User {
            return Ok(false);
        }
        if !message.text.contains(['/', '\\']) {
            return Ok(false);
        }
        let workspace_folder = match message.workspace_id.as_deref() {
            Some(workspace_id) => self
                .runtime_store
                .find_workspace(workspace_id)
                .await?
                .map(|ws| PathBuf::from(ws.path)),
            None => None,
        };
        let candidates = extract_report_images(&message.text, workspace_folder.as_deref());
        if candidates.is_empty() {
            return Ok(false);
        }
        let already_attached = self.runtime_store.report_picture_count(message_id).await?;
        let already_sources = self
            .runtime_store
            .report_picture_sources(&[message_id])
            .await?
            .remove(message_id)
            .unwrap_or_default();
        let runtime_dir = self.runtime_dir.clone();
        let id_owned = message_id.to_owned();
        let copied = tokio::time::timeout(
            COPY_TIMEOUT,
            tokio::task::spawn_blocking(move || {
                copy_report_images(
                    &runtime_dir,
                    &id_owned,
                    candidates,
                    already_attached,
                    already_sources,
                    CopyLimits::default(),
                )
            }),
        )
        .await;
        let Ok(Ok(copied)) = copied else {
            return Ok(false);
        };
        if copied.is_empty() {
            return Ok(false);
        }
        let accepted = self
            .runtime_store
            .attach_report_pictures(message_id, &copied, MAX_REPORT_PICTURES_PER_MESSAGE)
            .await?;
        for (attachment, _) in &copied {
            let kept = attachment
                .id
                .as_ref()
                .is_some_and(|id| accepted.contains(id));
            if !kept {
                let _ = fs::remove_file(&attachment.path);
            }
        }
        self.cleanup_orphan_report_pictures().await;
        Ok(!accepted.is_empty())
    }

    pub(super) async fn attach_assignment_report_pictures(&self, assignment_id: &str) -> bool {
        let latest = match self
            .runtime_store
            .latest_worker_message_id(assignment_id)
            .await
        {
            Ok(Some(id)) => id,
            Ok(None) => return false,
            Err(error) => {
                tracing::warn!(%error, assignment_id, "failed to look up worker report message");
                return false;
            }
        };
        self.attach_report_pictures(&latest).await
    }

    pub(super) async fn cleanup_orphan_report_pictures(&self) {
        let runtime_dir = self.runtime_dir.clone();
        let dirs = tokio::task::spawn_blocking(move || list_picture_dirs(&runtime_dir))
            .await
            .unwrap_or_default();
        if dirs.is_empty() {
            let _ = self
                .runtime_store
                .live_report_picture_message_ids(&[])
                .await;
            return;
        }
        let Ok(live) = self
            .runtime_store
            .live_report_picture_message_ids(&dirs)
            .await
        else {
            return;
        };
        let runtime_dir = self.runtime_dir.clone();
        let _ = tokio::task::spawn_blocking(move || {
            remove_orphan_picture_dirs(&runtime_dir, &dirs, &live)
        })
        .await;
    }
}

#[cfg(test)]
#[path = "report_pictures_tests.rs"]
mod report_pictures_tests;
