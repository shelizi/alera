//! `list_files` and `read_file`.

use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::super::{ErrorCode, ExternalError};
use super::path_rules::DenyList;
use super::worktree_view::{Found, Listed, WorktreeView};

const PAGE_ENTRIES: usize = 200;
const MAX_CONTENT_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
pub(super) struct ListArguments {
    path: Option<String>,
    depth: Option<usize>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ReadArguments {
    path: String,
    offset: Option<usize>,
    limit: Option<usize>,
}

pub(super) fn list_files(
    worktree: &Path,
    denied: DenyList,
    arguments: ListArguments,
) -> Result<Value, ExternalError> {
    let view = WorktreeView::open(worktree, denied)?;
    let start = arguments.path.unwrap_or_default();
    if !start.is_empty() && view.named(&start)? != Found::Directory {
        return Err(ErrorCode::NotFound.into());
    }
    let mut all = Vec::new();
    collect(
        &view,
        &start,
        arguments.depth.unwrap_or(1).clamp(1, 3),
        &mut all,
    )?;
    all.sort_by(|a, b| a.path.cmp(&b.path));
    // The cursor is the last path of the page before.
    let from = arguments.cursor.map_or(0, |cursor| {
        all.partition_point(|entry| entry.path <= cursor)
    });
    let page = all[from..].iter().take(PAGE_ENTRIES).collect::<Vec<_>>();
    let mut result = json!({
        "entries": page.iter().map(|entry| json!({
            "path": entry.path,
            "type": if entry.is_directory { "directory" } else { "file" },
            "size": entry.size,
        })).collect::<Vec<_>>(),
    });
    if from + page.len() < all.len() {
        result["nextCursor"] = json!(page.last().map(|entry| &entry.path));
    }
    Ok(result)
}

fn collect(
    view: &WorktreeView,
    folder: &str,
    depth: usize,
    all: &mut Vec<Listed>,
) -> Result<(), ExternalError> {
    for entry in view.entries(folder)? {
        if entry.is_directory && depth > 1 {
            collect(view, &entry.path, depth - 1, all)?;
        }
        all.push(entry);
    }
    Ok(())
}

pub(super) fn read_file(
    worktree: &Path,
    denied: DenyList,
    arguments: ReadArguments,
) -> Result<Value, ExternalError> {
    let view = WorktreeView::open(worktree, denied)?;
    let found = view.named(&arguments.path)?;
    let text = view.text(&arguments.path, found)?;
    // Line ends stay, so the content can be used as `oldText`.
    let lines = text.split_inclusive('\n').collect::<Vec<_>>();
    let first = arguments.offset.unwrap_or(1).max(1) - 1;
    let limit = arguments.limit.unwrap_or(500).clamp(1, 2000);
    let mut content = String::new();
    let mut next = first.min(lines.len());
    let mut truncated = false;
    while next < lines.len() && next - first < limit {
        let line = lines[next];
        if content.len() + line.len() > MAX_CONTENT_BYTES {
            // One line longer than a page is cut, so reading always moves on.
            if content.is_empty() {
                content.push_str(&line[..line.floor_char_boundary(MAX_CONTENT_BYTES)]);
                next += 1;
                truncated = true;
            }
            break;
        }
        content.push_str(line);
        next += 1;
    }
    let mut result = json!({
        "content": content,
        "sha256": hex::encode(Sha256::digest(text.as_bytes())),
        "totalLines": lines.len(),
    });
    // The rest of a cut line cannot be read.
    if truncated {
        result["truncated"] = json!(true);
    }
    if next < lines.len() {
        result["nextOffset"] = json!(next + 1);
    }
    Ok(result)
}
