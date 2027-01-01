//! `diff` from the commit the work started at, and `commit`.

use std::path::Path;
use std::time::{Duration, Instant};

use alera_core::git::{commit_external_changes, ExternalCommitError};
use alera_core::git_diff_mode::worktree_file_mode;
use alera_core::workspace_files::{HeldFile, MAX_REMOTE_READ_BYTES};
use git2::{Delta, DiffOptions, FileMode, Oid, Patch};
use serde::Deserialize;
use serde_json::{json, Value};

use super::super::{ErrorCode, ExternalError};
use super::gate::Gate;
use super::path_rules::{self, DenyList};
use super::worktree_view::{git_error, Found, WorktreeView};

const MAX_FILES: usize = 500;
/// After this long the rest is left out and the result says `truncated`.
const DIFF_TIME: Duration = Duration::from_secs(10);
/// Both are sizes as JSON, and together with the rest of a result they stay
/// within 256 KiB.
const FILE_LIST_BYTES: usize = 126 * 1024;
const PATCH_PAGE_BYTES: usize = 128 * 1024;

#[derive(Deserialize)]
pub(super) struct DiffArguments {
    path: Option<String>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CommitArguments {
    message: String,
    paths: Option<Vec<String>>,
}

pub(super) fn diff(
    worktree: &Path,
    base_commit: &str,
    denied: DenyList,
    arguments: DiffArguments,
) -> Result<Value, ExternalError> {
    diff_within(worktree, base_commit, denied, arguments, DIFF_TIME)
}

fn diff_within(
    worktree: &Path,
    base_commit: &str,
    denied: DenyList,
    arguments: DiffArguments,
    time: Duration,
) -> Result<Value, ExternalError> {
    let started = Instant::now();
    let view = WorktreeView::open(worktree, denied)?;
    let only = arguments.path;
    if let Some(only) = &only {
        view.named(only)?;
    }
    // The cursor is a byte position in the whole patch.
    let from = match &arguments.cursor {
        Some(cursor) => cursor
            .parse::<usize>()
            .map_err(|_| ErrorCode::InvalidArguments)?,
        None => 0,
    };
    let base = Oid::from_str(base_commit).map_err(git_error)?;
    let tree = view
        .repo
        .find_commit(base)
        .and_then(|commit| commit.tree())
        .map_err(git_error)?;
    let head = view
        .repo
        .head()
        .and_then(|head| head.peel_to_commit())
        .map_err(git_error)?;
    let mut options = DiffOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .include_typechange(true)
        .ignore_submodules(true)
        .max_size(MAX_REMOTE_READ_BYTES as i64);
    let diff = view
        .repo
        .diff_tree_to_workdir_with_index(Some(&tree), Some(&mut options))
        .map_err(git_error)?;

    let mut files = Vec::new();
    let mut hidden = 0;
    let mut patch = String::new();
    let mut position = 0;
    let mut more = false;
    let mut listed_bytes = 0;
    let mut used = 0;
    let mut truncated = false;
    for (index, delta) in diff.deltas().enumerate() {
        if started.elapsed() >= time {
            truncated = true;
            break;
        }
        let file = match delta.status() {
            Delta::Deleted => delta.old_file(),
            _ => delta.new_file(),
        };
        let path = file.path().and_then(Path::to_str);
        if let (Some(only), Some(path)) = (&only, path) {
            let inside = path
                .strip_prefix(only.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
            if !inside {
                continue;
            }
        }
        let modes = [
            delta.old_file().mode(),
            worktree_file_mode(&delta.new_file(), Some(view.path())),
        ];
        let special = modes
            .iter()
            .any(|mode| matches!(mode, FileMode::Link | FileMode::Commit));
        let Some(path) = path.filter(|path| !special && shows(&view, path)) else {
            hidden += 1;
            continue;
        };
        // Held while libgit2 reads the file by its path, so what is shown is
        // the file whose names were counted.
        let on_disk = view.path().join(path);
        let held = match delta.status() {
            Delta::Deleted => None,
            _ => match HeldFile::open(&on_disk) {
                Ok(held) => Some(held),
                Err(_) => {
                    hidden += 1;
                    continue;
                }
            },
        };
        if truncated || files.len() == MAX_FILES {
            truncated = true;
            continue;
        }
        let Some(mut one) = Patch::from_diff(&diff, index).map_err(git_error)? else {
            continue;
        };
        let (_, added, removed) = one.line_stats().map_err(git_error)?;
        if held.as_ref().is_some_and(|held| !held.is_still(&on_disk)) {
            hidden += 1;
            continue;
        }
        let listed = json!({
            "path": path,
            "status": match delta.status() {
                Delta::Added | Delta::Untracked => "added",
                Delta::Deleted => "deleted",
                _ => "modified",
            },
            "added": added,
            "removed": removed,
        });
        listed_bytes += listed.to_string().len() + 1;
        if listed_bytes > FILE_LIST_BYTES {
            truncated = true;
            continue;
        }
        files.push(listed);
        if !more {
            let text = one.to_buf().map_err(git_error)?;
            let text = String::from_utf8_lossy(&text);
            more = !append_page(&mut patch, &mut used, &text, position, from);
            position += text.len();
        }
    }
    let mut result = json!({
        "base": base_commit,
        "head": head.id().to_string(),
        "files": files,
        "patch": patch,
        "hiddenFiles": hidden,
    });
    if truncated {
        result["truncated"] = json!(true);
    }
    if more {
        result["nextCursor"] =
            json!((from + result["patch"].as_str().map_or(0, str::len)).to_string());
    }
    Ok(result)
}

/// Adds the part of `text`, which starts at `position` of the whole patch,
/// that belongs to the page starting at `from`. False when the page is full.
/// `used` is the size of the page as JSON.
fn append_page(
    page: &mut String,
    used: &mut usize,
    text: &str,
    position: usize,
    from: usize,
) -> bool {
    if position + text.len() <= from {
        return true;
    }
    for character in text[text.ceil_char_boundary(from.saturating_sub(position))..].chars() {
        let size = json_bytes(character);
        if *used + size > PATCH_PAGE_BYTES {
            return false;
        }
        *used += size;
        page.push(character);
    }
    true
}

/// How many bytes a character takes inside a JSON string.
fn json_bytes(character: char) -> usize {
    match character {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        '\0'..='\u{1f}' => 6,
        _ => character.len_utf8(),
    }
}

/// A changed path may be shown or committed. Git already left out what it
/// ignores and does not track.
fn shows(view: &WorktreeView, path: &str) -> bool {
    !view.denies(path, false)
        && path_rules::segments(path).is_ok_and(|segments| {
            matches!(
                view.locate(&segments),
                Ok(Found::File { .. } | Found::Missing | Found::Blocked)
            )
        })
}

/// The caller holds the lock of the worktree.
pub(super) fn commit(
    worktree: &Path,
    branch: &str,
    denied: DenyList,
    arguments: CommitArguments,
    gate: &Gate,
) -> Result<Value, ExternalError> {
    let message = arguments.message.trim();
    if message.is_empty() || message.contains('\0') || message.chars().count() > 2000 {
        return Err(ErrorCode::InvalidArguments.into());
    }
    let view = WorktreeView::open(worktree, denied)?;
    if let Some(paths) = &arguments.paths {
        if paths.len() > 200 {
            return Err(ErrorCode::InvalidArguments.into());
        }
        for path in paths {
            view.named(path)?;
        }
    }
    let committed = commit_external_changes(
        view.path(),
        branch,
        message,
        arguments.paths.as_deref(),
        &|path| shows(&view, path),
        &|| gate.open(),
    )
    .map_err(|error| match error {
        ExternalCommitError::Withdrawn => gate.refusal(),
        ExternalCommitError::LinkedFile => ErrorCode::LinkedFile,
        ExternalCommitError::RepoBusy => ErrorCode::RepoBusy,
        ExternalCommitError::SigningRequired => ErrorCode::SigningRequired,
        ExternalCommitError::FilteredFile => ErrorCode::PathDenied,
        ExternalCommitError::NothingToCommit => ErrorCode::NothingToCommit,
        ExternalCommitError::Git(_) => ErrorCode::Internal,
    })?;
    Ok(json!({ "commit": committed.commit, "files": committed.files }))
}

#[cfg(test)]
mod time_tests {
    use super::*;

    #[test]
    fn a_diff_that_takes_too_long_says_it_was_cut() {
        let folder = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(folder.path()).unwrap();
        let who = git2::Signature::now("a", "a@example.com").unwrap();
        let tree = repo.index().unwrap().write_tree().unwrap();
        let tree = repo.find_tree(tree).unwrap();
        let base = repo
            .commit(Some("HEAD"), &who, &who, "base", &tree, &[])
            .unwrap();
        std::fs::write(folder.path().join("new.txt"), "x").unwrap();
        let arguments = DiffArguments {
            path: None,
            cursor: None,
        };
        let result = diff_within(
            folder.path(),
            &base.to_string(),
            DenyList::default(),
            arguments,
            Duration::ZERO,
        )
        .unwrap();
        assert_eq!(result["truncated"], true);
        assert_eq!(result["files"], json!([]));
    }
}
