//! `search_text`, bounded in files, bytes and time.

use std::path::Path;
use std::time::{Duration, Instant};

use alera_core::workspace_files::MAX_REMOTE_READ_BYTES;
use globset::{GlobBuilder, GlobMatcher};
use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{json, Value};

use super::super::{ErrorCode, ExternalError};
use super::path_rules::DenyList;
use super::worktree_view::{Found, Listed, WorktreeView};

const MAX_LINE_CHARS: usize = 300;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SearchArguments {
    query: String,
    #[serde(default)]
    regex: bool,
    path: Option<String>,
    glob: Option<String>,
    max_results: Option<usize>,
}

#[derive(Clone, Copy)]
pub(super) struct SearchLimits {
    pub(super) files: usize,
    pub(super) bytes: u64,
    pub(super) time: Duration,
}

impl Default for SearchLimits {
    fn default() -> Self {
        Self {
            files: 5000,
            bytes: 64 * 1024 * 1024,
            time: Duration::from_secs(10),
        }
    }
}

pub(super) fn search_text(
    worktree: &Path,
    denied: DenyList,
    arguments: SearchArguments,
    limits: SearchLimits,
) -> Result<Value, ExternalError> {
    let started = Instant::now();
    let pattern = if arguments.regex {
        arguments.query
    } else {
        regex::escape(&arguments.query)
    };
    let pattern = RegexBuilder::new(&pattern)
        .size_limit(1024 * 1024)
        .build()
        .map_err(|_| ErrorCode::InvalidArguments)?;
    let glob = arguments.glob.as_deref().map(matcher).transpose()?;
    let view = WorktreeView::open(worktree, denied)?;
    let start = arguments.path.unwrap_or_default();
    if !start.is_empty() && view.named(&start)? != Found::Directory {
        return Err(ErrorCode::NotFound.into());
    }
    let wanted = arguments.max_results.unwrap_or(50).clamp(1, 100);

    let mut matches = Vec::new();
    let mut truncated = false;
    let (mut files, mut bytes) = (0, 0);
    // A stack in reverse order, so files come out sorted by folder.
    let mut pending = reversed(view.entries(&start)?);
    'walk: while let Some(entry) = pending.pop() {
        if started.elapsed() >= limits.time {
            truncated = true;
            break;
        }
        if entry.is_directory {
            match view.entries(&entry.path) {
                Ok(entries) => pending.extend(reversed(entries)),
                // One unreadable folder leaves the rest of the search usable.
                Err(_) => truncated = true,
            }
            continue;
        }
        if glob.as_ref().is_some_and(|glob| !glob.accepts(&entry.path)) {
            continue;
        }
        if entry.size > MAX_REMOTE_READ_BYTES {
            truncated = true;
            continue;
        }
        files += 1;
        bytes += entry.size;
        if files > limits.files || bytes > limits.bytes {
            truncated = true;
            break;
        }
        let found = Found::File {
            size: entry.size,
            readonly: false,
        };
        // Binary and changing files are passed over, not an error.
        let Ok(text) = view.text(&entry.path, found) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            let Some(hit) = pattern.find(line) else {
                continue;
            };
            if matches.len() == wanted {
                truncated = true;
                break 'walk;
            }
            matches.push(json!({
                "path": entry.path,
                "line": number + 1,
                "text": excerpt(line, hit.start()),
            }));
        }
    }
    Ok(json!({ "matches": matches, "truncated": truncated }))
}

fn reversed(mut entries: Vec<Listed>) -> Vec<Listed> {
    entries.reverse();
    entries
}

struct FileGlob {
    matcher: GlobMatcher,
    /// A pattern without `/` is about the file name alone.
    whole_path: bool,
}

impl FileGlob {
    fn accepts(&self, path: &str) -> bool {
        let subject = if self.whole_path {
            path
        } else {
            path.rsplit('/').next().unwrap_or(path)
        };
        self.matcher.is_match(subject)
    }
}

fn matcher(glob: &str) -> Result<FileGlob, ErrorCode> {
    let built = GlobBuilder::new(glob)
        .literal_separator(true)
        .build()
        .map_err(|_| ErrorCode::InvalidArguments)?;
    Ok(FileGlob {
        matcher: built.compile_matcher(),
        whole_path: glob.contains('/'),
    })
}

/// At most 300 characters of a line, with the match inside them.
fn excerpt(line: &str, at: usize) -> String {
    let before = line[..at].chars().count();
    let skip = before.saturating_sub(MAX_LINE_CHARS / 3);
    line.chars().skip(skip).take(MAX_LINE_CHARS).collect()
}
