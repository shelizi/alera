use std::path::Path;
use std::time::{Duration, Instant};

use alera_core::workspace_files::{
    DEFAULT_QUICK_OPEN_EXCLUDED_DIRECTORIES, MAX_REMOTE_READ_BYTES, WorkspaceFileRoot,
    is_protected_workspace_path, nested_git_worktree_paths, read_workspace_file_range_from_root,
};
use regex::RegexBuilder;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::terminal_host::host_error::{HostError, HostResult};

const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_SCAN_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 30_000;
const MAX_MATCHES: usize = 200;
const MAX_SEARCH_TIME: Duration = Duration::from_secs(12);
const MAX_PATH_BYTES: usize = 4096;
const MAX_RESULT_BYTES: usize = 256 * 1024;

pub(super) fn search(root: &WorkspaceFileRoot, query: &str, case_sensitive: bool) -> HostResult<Value> {
    if query.is_empty()
        || query.encode_utf16().count() > 256
        || query.contains(['\r', '\n', '\0'])
    {
        return Err(HostError::format("Search requires 1–256 UTF-16 units on one line"));
    }
    let regex = RegexBuilder::new(&regex::escape(query))
        .case_insensitive(!case_sensitive)
        .build()
        .map_err(|_| HostError::format("Invalid search text"))?;
    let start = Instant::now();
    let base = root.canonical_path();
    let worktrees = nested_git_worktree_paths(base);
    let mut builder = ignore::WalkBuilder::new(base);
    builder
        .follow_links(false)
        .hidden(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .require_git(false)
        .filter_entry(move |entry| {
            let path = entry.path();
            if entry.depth() == 0 {
                return true;
            }
            if is_protected_workspace_path(path) || worktrees.contains(path) {
                return false;
            }
            !entry.file_type().is_some_and(|kind| {
                kind.is_symlink()
                    || (kind.is_dir()
                        && path.file_name().and_then(|name| name.to_str()).is_some_and(|name| {
                            DEFAULT_QUICK_OPEN_EXCLUDED_DIRECTORIES.iter()
                                .any(|excluded| name.eq_ignore_ascii_case(excluded))
                        }))
            })
        });
    let mut items = Vec::new();
    let mut visited = 0;
    let mut scanned = 0;
    let mut skipped = 0;
    let mut bytes = 0;
    let mut result_bytes = 0;
    let mut limited = false;
    'walk: for entry in builder.build() {
        if start.elapsed() >= MAX_SEARCH_TIME || visited >= MAX_ENTRIES {
            limited = true;
            break;
        }
        visited += 1;
        let Ok(entry) = entry else {
            skipped += 1;
            continue;
        };
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(relative) = path.strip_prefix(base).ok().and_then(Path::to_str) else {
            skipped += 1;
            continue;
        };
        #[cfg(windows)]
        let relative = relative.replace('\\', "/");
        #[cfg(not(windows))]
        let relative = relative.to_owned();
        if relative.len() > MAX_PATH_BYTES || relative.contains('\\') || relative.contains(':') {
            skipped += 1;
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            skipped += 1;
            continue;
        };
        let size = metadata.len();
        if size > MAX_FILE_BYTES {
            skipped += 1;
            continue;
        }
        if bytes + size > MAX_SCAN_BYTES {
            limited = true;
            break;
        }
        // All reads use the existing pinned root, including no-follow opens of
        // every component. The walker is only a source of candidate paths.
        let Ok(first) = read_workspace_file_range_from_root(root, &relative, 0, MAX_REMOTE_READ_BYTES) else {
            skipped += 1;
            continue;
        };
        bytes += first.bytes.len() as u64;
        if !first.is_text {
            continue;
        }
        if first.total_bytes != size {
            skipped += 1;
            continue;
        }
        let mut content = first.bytes;
        if first.next_offset < size {
            let Ok(rest) = read_workspace_file_range_from_root(
                root, &relative, first.next_offset, MAX_REMOTE_READ_BYTES,
            ) else {
                skipped += 1;
                continue;
            };
            bytes += rest.bytes.len() as u64;
            if rest.total_bytes != size || rest.next_offset != size || !rest.is_text {
                skipped += 1;
                continue;
            }
            content.extend(rest.bytes);
        }
        let Ok(text) = std::str::from_utf8(&content) else {
            skipped += 1;
            continue;
        };
        if text.contains('\0') {
            continue;
        }
        scanned += 1;
        // Dart's UTF-8 decoder strips a leading BOM. Align wire positions.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut hash = None;
        for (line, source) in text.lines().enumerate() {
            if start.elapsed() >= MAX_SEARCH_TIME {
                limited = true;
                break 'walk;
            }
            let mut previous_end = 0;
            let mut column = 1;
            for hit in regex.find_iter(source) {
                if items.len() >= MAX_MATCHES {
                    limited = true;
                    break 'walk;
                }
                column += source[previous_end..hit.start()].encode_utf16().count();
                let matched = hit.as_str();
                let before = source[..hit.start()].chars().rev().take(48).collect::<Vec<_>>();
                let before = before.into_iter().rev().collect::<String>();
                let after = source[hit.end()..].chars().take(48).collect::<String>();
                let sha = hash.get_or_insert_with(|| hex::encode(Sha256::digest(text.as_bytes())));
                let item = json!({
                    "relativePath": relative,
                    "line": line + 1,
                    "column": column,
                    "matched": matched,
                    "before": before,
                    "after": after,
                    "textSha256": sha,
                });
                result_bytes += item.to_string().len();
                if result_bytes > MAX_RESULT_BYTES {
                    limited = true;
                    break 'walk;
                }
                items.push(item);
                column += matched.encode_utf16().count();
                previous_end = hit.end();
            }
        }
    }
    Ok(json!({
        "items": items,
        "scannedFiles": scanned,
        "skippedFiles": skipped,
        "limited": limited,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::workspace_files::open_workspace_file_root;
    use std::fs;

    #[test]
    fn mobile_content_search_literal_unicode_positions_and_exclusions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        fs::create_dir(path.join("src")).unwrap();
        fs::create_dir(path.join("node_modules")).unwrap();
        fs::create_dir(path.join(".git")).unwrap();
        fs::write(path.join(".gitignore"), "ignored.txt\n").unwrap();
        fs::write(path.join("src/a.txt"), "😀A.b a.B\r\n中文 a.b\n").unwrap();
        fs::write(path.join("src/other.txt"), "axb").unwrap();
        fs::write(path.join("node_modules/generated.txt"), "a.b").unwrap();
        fs::write(path.join(".git/config"), "a.b").unwrap();
        fs::write(path.join("ignored.txt"), "a.b").unwrap();
        fs::write(path.join("binary.txt"), b"a.b\0").unwrap();
        fs::write(path.join("large.txt"), vec![b'a'; MAX_FILE_BYTES as usize + 1]).unwrap();
        let root = open_workspace_file_root(&path.to_string_lossy()).unwrap();
        let result = search(&root, "a.b", false).unwrap();
        let rows = result["items"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["relativePath"], "src/a.txt");
        assert_eq!(rows[0]["column"], 3);
        assert_eq!(rows[1]["column"], 7);
        assert_eq!(rows[2]["line"], 2);
        assert_eq!(rows[2]["column"], 4);
        assert!(result["skippedFiles"].as_u64().unwrap() >= 1);
        assert_eq!(search(&root, "a.b", true).unwrap()["items"].as_array().unwrap().len(), 1);
        assert!(search(&root, "\n", true).is_err());
    }

    #[test]
    fn mobile_content_search_result_bound_and_cross_chunk_text() {
        let dir = tempfile::tempdir().unwrap();
        let mut text = "x".repeat(MAX_REMOTE_READ_BYTES as usize - 1);
        text.push_str("😀 needle\n");
        fs::write(dir.path().join("cross.txt"), &text).unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        let result = search(&root, "needle", true).unwrap();
        let rows = result["items"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["column"], MAX_REMOTE_READ_BYTES + 3);
        fs::write(dir.path().join("dense.txt"), "hit\n".repeat(MAX_MATCHES + 1)).unwrap();
        let result = search(&root, "hit", true).unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), MAX_MATCHES);
        assert_eq!(result["limited"], true);
    }

    #[cfg(unix)]
    #[test]
    fn mobile_content_search_does_not_follow_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("outside.txt"), "unique").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("alias")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("outside.txt"), dir.path().join("file.txt")).unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        assert!(search(&root, "unique", true).unwrap()["items"].as_array().unwrap().is_empty());
    }
}
