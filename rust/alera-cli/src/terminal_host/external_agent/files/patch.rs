//! `apply_patch`: every change is checked before the first one is written.

use std::path::Path;

use alera_core::workspace_files::{
    create_workspace_directory_from_root, create_workspace_text_from_root,
    move_workspace_text_to_trash_if, open_workspace_text_trash, write_workspace_text_if,
    MAX_REMOTE_EDIT_BYTES,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::super::{ErrorCode, ExternalError};
use super::gate::Gate;
use super::path_rules::{self, DenyList};
use super::worktree_view::{file_error, Found, WorktreeView};
use super::write_guard::WriteGuard;

const MAX_ARGUMENT_BYTES: usize = 192 * 1024;

#[derive(Deserialize)]
pub(super) struct PatchArguments {
    changes: Vec<Change>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", rename_all_fields = "camelCase")]
enum Change {
    Create {
        path: String,
        content: String,
    },
    Update {
        path: String,
        expected_sha256: String,
        content: Option<String>,
        edits: Option<Vec<Edit>>,
    },
    Delete {
        path: String,
        expected_sha256: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edit {
    old_text: String,
    new_text: String,
}

impl Change {
    fn path(&self) -> &str {
        match self {
            Self::Create { path, .. } | Self::Update { path, .. } | Self::Delete { path, .. } => {
                path
            }
        }
    }
}

enum Step {
    Create { content: String },
    Update { expected: String, content: String },
    Delete { expected: String },
}

struct Planned {
    path: String,
    step: Step,
}

pub(super) fn parse(arguments: &Map<String, Value>) -> Result<PatchArguments, ExternalError> {
    let size = serde_json::to_vec(arguments).map_err(|_| ErrorCode::InvalidArguments)?;
    if size.len() > MAX_ARGUMENT_BYTES {
        return Err(ErrorCode::TooLarge.into());
    }
    serde_json::from_value(Value::Object(arguments.clone()))
        .map_err(|_| ErrorCode::InvalidArguments.into())
}

/// The caller holds the lock of the worktree.
pub(super) fn apply_patch(
    worktree: &Path,
    runtime_dir: &Path,
    assignment_id: &str,
    denied: DenyList,
    arguments: PatchArguments,
    gate: &Gate,
) -> Result<Value, ExternalError> {
    let view = WorktreeView::open(worktree, denied)?;
    distinct(&arguments.changes)?;
    // The whole batch is looked at together, and before anything is written.
    let guard = WriteGuard::new(&view.repo, view.path());
    let paths = arguments
        .changes
        .iter()
        .map(Change::path)
        .collect::<Vec<_>>();
    for path in &paths {
        path_rules::segments(path)?;
        guard.check(path, &paths)?;
    }
    let planned = arguments
        .changes
        .into_iter()
        .map(|change| plan(&view, change))
        .collect::<Result<Vec<_>, _>>()?;

    let trash = if planned
        .iter()
        .any(|planned| matches!(planned.step, Step::Delete { .. }))
    {
        let id = format!("external-{assignment_id}");
        Some(open_workspace_text_trash(runtime_dir, &id, &view.root).map_err(file_error)?)
    } else {
        None
    };

    // Deletions first: a full trash is the likeliest failure, and it then
    // stops the batch before anything else changed.
    let mut order = (0..planned.len()).collect::<Vec<_>>();
    order.sort_by_key(|&position| !matches!(planned[position].step, Step::Delete { .. }));
    let mut applied = Vec::new();
    for position in order {
        let Planned { path, step } = &planned[position];
        let written = match step {
            Step::Create { content } => create(&view, path, content, gate),
            Step::Update { expected, content } => {
                write_workspace_text_if(&view.root, path, expected, content, &|| gate.open())
                    .map(|_| ())
                    .map_err(file_error)
            }
            Step::Delete { expected } => trash
                .as_ref()
                .ok_or_else(|| ErrorCode::Internal.into())
                .and_then(|trash| {
                    move_workspace_text_to_trash_if(&view.root, trash, path, expected, &|| {
                        gate.open()
                    })
                    .map(|_| ())
                    .map_err(file_error)
                }),
        };
        // A withdrawn change says why, and what had landed before.
        if written.is_err() && gate.was_refused() {
            return Err(ExternalError {
                code: gate.refusal(),
                applied,
            });
        }
        match written {
            Ok(()) => applied.push(path.clone()),
            Err(error) if applied.is_empty() => return Err(error),
            Err(_) => {
                return Err(ExternalError {
                    code: ErrorCode::Internal,
                    applied,
                });
            }
        }
    }
    Ok(json!({
        "files": planned.iter().map(|Planned { path, step }| match step {
            Step::Create { content } => file_result(path, "create", Some(content)),
            Step::Update { content, .. } => file_result(path, "update", Some(content)),
            Step::Delete { .. } => file_result(path, "delete", None),
        }).collect::<Vec<_>>(),
    }))
}

fn file_result(path: &str, op: &str, content: Option<&str>) -> Value {
    let mut result = json!({ "path": path, "op": op });
    if let Some(content) = content {
        result["sha256"] = json!(sha256(content));
    }
    result
}

/// Each path once, and no path inside another. Letter case is ignored, because
/// two spellings are one file on Windows and macOS.
fn distinct(changes: &[Change]) -> Result<(), ExternalError> {
    let mut paths = changes
        .iter()
        .map(|change| format!("{}/", change.path().to_lowercase()))
        .collect::<Vec<_>>();
    paths.sort();
    // With the trailing `/`, everything inside a path sorts right after it.
    if paths.windows(2).any(|pair| pair[1].starts_with(&pair[0])) {
        return Err(ErrorCode::InvalidArguments.into());
    }
    Ok(())
}

fn plan(view: &WorktreeView, change: Change) -> Result<Planned, ExternalError> {
    let path = change.path().to_owned();
    let found = view.named(&path)?;
    let step = match change {
        Change::Create { content, .. } => {
            match found {
                Found::Missing => {}
                Found::Blocked => return Err(ErrorCode::PathDenied.into()),
                Found::File { .. } | Found::Directory => return Err(ErrorCode::StaleFile.into()),
            }
            Step::Create {
                content: bounded(content)?,
            }
        }
        Change::Update {
            expected_sha256,
            content,
            edits,
            ..
        } => {
            let current = current(view, &path, found, &expected_sha256)?;
            let content = match (content, edits) {
                (Some(content), None) => content,
                (None, Some(edits)) => edited(current, &edits)?,
                _ => return Err(ErrorCode::InvalidArguments.into()),
            };
            Step::Update {
                expected: expected_sha256,
                content: bounded(content)?,
            }
        }
        Change::Delete {
            expected_sha256, ..
        } => {
            current(view, &path, found, &expected_sha256)?;
            Step::Delete {
                expected: expected_sha256,
            }
        }
    };
    Ok(Planned { path, step })
}

/// The text of a file that is about to be replaced or removed.
fn current(
    view: &WorktreeView,
    path: &str,
    found: Found,
    expected: &str,
) -> Result<String, ExternalError> {
    if matches!(found, Found::File { readonly: true, .. }) {
        return Err(ErrorCode::PathDenied.into());
    }
    let text = view.text(path, found)?;
    if sha256(&text) != expected {
        return Err(ErrorCode::StaleFile.into());
    }
    Ok(text)
}

fn edited(mut text: String, edits: &[Edit]) -> Result<String, ExternalError> {
    for edit in edits {
        let at = text.find(&edit.old_text).ok_or(ErrorCode::StaleFile)?;
        // Searching again one character later also counts overlapping places.
        let after = at + text[at..].chars().next().map_or(1, char::len_utf8);
        if edit.old_text.is_empty() || text[after..].contains(&edit.old_text) {
            return Err(ErrorCode::StaleFile.into());
        }
        text.replace_range(at..at + edit.old_text.len(), &edit.new_text);
        if text.len() > MAX_REMOTE_EDIT_BYTES {
            return Err(ErrorCode::TooLarge.into());
        }
    }
    Ok(text)
}

fn bounded(content: String) -> Result<String, ExternalError> {
    if content.len() > MAX_REMOTE_EDIT_BYTES {
        return Err(ErrorCode::TooLarge.into());
    }
    if content.contains('\0') {
        return Err(ErrorCode::NotText.into());
    }
    Ok(content)
}

fn create(
    view: &WorktreeView,
    path: &str,
    content: &str,
    gate: &Gate,
) -> Result<(), ExternalError> {
    if !gate.open() {
        return Err(gate.refusal().into());
    }
    let segments = path_rules::segments(path)?;
    for length in 1..segments.len() {
        match view.locate(&segments[..length])? {
            Found::Directory => {}
            Found::Missing => {
                let parent = segments[..length - 1].join("/");
                create_workspace_directory_from_root(&view.root, &parent, segments[length - 1])
                    .map_err(file_error)?;
            }
            _ => return Err(ErrorCode::StaleFile.into()),
        }
    }
    create_workspace_text_from_root(&view.root, path, content)
        .map(|_| ())
        .map_err(file_error)
}

fn sha256(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}
