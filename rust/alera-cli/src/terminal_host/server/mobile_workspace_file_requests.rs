use std::path::{Component, Path, PathBuf};

use git2::{Delta, DiffFormat, DiffOptions, Index, Oid, Repository, Status, StatusOptions};

use alera_core::git::{apply_index_changes, HeadIndexEntries, IndexChange};
use alera_core::runtime::{GitReadWorkspace, RuntimeStore, Workspace};
use alera_core::workspace_files::{
    DEFAULT_QUICK_OPEN_EXCLUDED_DIRECTORIES, MAX_REMOTE_EDIT_BYTES, WorkspaceFileErrorKind,
    WorkspaceFileRoot, WorkspaceQuickOpenSession, create_workspace_directory_from_root,
    create_workspace_text_from_root,
    is_protected_workspace_path, list_workspace_directory_view_from_root, list_workspace_text_trash,
    WorkspaceDirectoryView,
    move_workspace_text_from_root, move_workspace_text_to_trash, open_workspace_file_root,
    open_workspace_text_trash, read_workspace_file_range_from_root,
    rename_workspace_text_from_root, restore_workspace_text_from_trash,
    search_workspace_quick_open_session, refresh_workspace_quick_open_session_without_symlinks,
    stop_workspace_quick_open_session, write_workspace_text_from_root,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{error_response, ok_response};

use super::mobile_workspace_file_paths::prompt_attachment_root;
use super::request_route_policy::MobileWorkspaceFileOperation;
use super::requests::{optional_string_key, require_string_key};
use super::{ServerActor, ServerCommand};

#[cfg(test)]
#[path = "../../../../test_support/git_stage_discard_contract.rs"]
mod shared_stage_discard_contract;

#[path = "mobile_workspace_git_sync.rs"]
mod mobile_workspace_git_sync;
#[path = "mobile_workspace_regular_rename.rs"]
mod mobile_workspace_regular_rename;
#[path = "mobile_workspace_directory_relocate.rs"]
mod mobile_workspace_directory_relocate;
#[path = "mobile_workspace_git_stash.rs"]
mod mobile_workspace_git_stash;
#[path = "mobile_workspace_git_branches.rs"]
mod mobile_workspace_git_branches;
#[path = "mobile_workspace_git_commit_access.rs"]
mod mobile_workspace_git_commit_access;
#[path = "mobile_workspace_git_ref_scan.rs"]
mod mobile_workspace_git_ref_scan;
#[path = "mobile_workspace_git_branch_remote.rs"]
mod mobile_workspace_git_branch_remote;
#[path = "mobile_workspace_git_remote_checkout.rs"]
mod mobile_workspace_git_remote_checkout;
pub(super) use mobile_workspace_git_remote_checkout::apply as apply_remote_checkout;
#[path = "mobile_workspace_git_checkout.rs"]
mod mobile_workspace_git_checkout;
#[path = "mobile_workspace_git_integrate.rs"]
mod mobile_workspace_git_integrate;
#[path = "mobile_workspace_git_archive.rs"]
mod mobile_workspace_git_archive;
#[path = "mobile_workspace_upload.rs"]
mod mobile_workspace_upload;
#[path = "mobile_workspace_zip.rs"]
mod mobile_workspace_zip;
#[path = "mobile_workspace_entry_details.rs"]
mod mobile_workspace_entry_details;
#[path = "mobile_workspace_git_history_cache.rs"]
mod mobile_workspace_git_history_cache;
#[path = "mobile_workspace_git_history_identity.rs"]
mod mobile_workspace_git_history_identity;
#[cfg(test)]
#[path = "mobile_workspace_git_saved_branch_tests.rs"]
mod mobile_workspace_git_saved_branch_tests;
#[path = "mobile_workspace_git_history_delta.rs"]
mod mobile_workspace_git_history_delta;
#[path = "mobile_workspace_git_list_delta.rs"]
mod mobile_workspace_git_list_delta;
#[path = "mobile_workspace_git_status_preview.rs"]
mod mobile_workspace_git_status_preview;
#[path = "mobile_workspace_git_status_batch.rs"]
mod mobile_workspace_git_status_batch;
#[path = "mobile_workspace_git_diff_snapshot.rs"]
mod mobile_workspace_git_diff_snapshot;
#[path = "mobile_workspace_git_patch_budget.rs"]
mod mobile_workspace_git_patch_budget;
#[path = "mobile_workspace_git_ai_review.rs"]
mod mobile_workspace_git_ai_review;
#[path = "mobile_workspace_git_file_history.rs"]
mod mobile_workspace_git_file_history;
#[path = "mobile_workspace_git_file_compare.rs"]
mod mobile_workspace_git_file_compare;
#[path = "mobile_workspace_git_blame.rs"]
mod mobile_workspace_git_blame;
#[path = "mobile_workspace_git_discard.rs"]
mod mobile_workspace_git_discard;
#[path = "mobile_workspace_git_hosted_reviews.rs"]
mod mobile_workspace_git_hosted_reviews;
#[path = "mobile_workspace_git_retained_review.rs"]
mod mobile_workspace_git_retained_review;
#[path = "mobile_workspace_git_partial_stage.rs"]
mod mobile_workspace_git_partial_stage;
#[path = "mobile_workspace_git_ignore.rs"]
mod mobile_workspace_git_ignore;
#[path = "mobile_workspace_git_scope.rs"]
mod mobile_workspace_git_scope;
#[path = "mobile_workspace_content_search.rs"]
mod mobile_workspace_content_search;
#[path = "mobile_workspace_content_cursor.rs"]
mod mobile_workspace_content_cursor;
#[path = "mobile_workspace_filename_cursor.rs"]
mod mobile_workspace_filename_cursor;
#[path = "mobile_workspace_content_options.rs"]
mod mobile_workspace_content_options;
#[path = "mobile_workspace_content_index.rs"]
mod mobile_workspace_content_index;
#[path = "mobile_workspace_watch.rs"]
pub(super) mod mobile_workspace_watch;
#[path = "mobile_workspace_language.rs"]
mod mobile_workspace_language;
pub(in crate::terminal_host) use mobile_workspace_language::LocalLanguageApprovals;

pub(super) fn note_workspace_content_change(root: &Path, event: Option<&notify::Event>) {
    mobile_workspace_git_status_preview::note_event(root, event);
    mobile_workspace_content_index::note_change(root, event);
}

static MOBILE_CONTENT_SEARCH_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

// Serialize mobile Git writes across devices, including linked worktrees.
static MOBILE_GIT_WRITE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Successful writes with an explicitly resolved workspace scope only.
/// Reviews, reads, session-only requests and failed writes do not emit.
fn changed_mobile_workspace(
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
    result: &HostResult<Value>,
) -> Option<String> {
    use MobileWorkspaceFileOperation::*;
    if result.is_err() || !matches!(operation,
        WorkspaceDirectoryCreate | WorkspaceFileCreate | WorkspaceFileWrite |
        WorkspaceFileRename | WorkspaceFileMove | WorkspaceFileTrash |
        WorkspaceTrashRestore | WorkspaceGitStage | WorkspaceGitStageBatch |
        WorkspaceGitCommit | WorkspaceGitSync | WorkspaceGitStashSave |
        WorkspaceGitStashApply | WorkspaceGitStashDrop | WorkspaceGitStashPop |
        WorkspaceGitDiscard | WorkspaceGitIgnore | WorkspaceGitBranchMutate |
        WorkspaceGitCheckoutApply | WorkspaceGitIntegrate
    ) {
        return None;
    }
    payload.get("workspaceId").and_then(Value::as_str)
        .filter(|id| !id.is_empty()).map(str::to_owned)
}

impl ServerActor {
    pub(super) fn start_mobile_workspace_file_request(
        &self,
        client_id: u64,
        request_id: i64,
        operation: MobileWorkspaceFileOperation,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<()> {
        if operation == MobileWorkspaceFileOperation::WorkspaceLanguageNavigate {
            return mobile_workspace_language::start(self, client_id, request_id, request_type, payload);
        }
        if operation == MobileWorkspaceFileOperation::WorkspaceLanguageStatus {
            return mobile_workspace_language::start_status(self, client_id, request_id, request_type, payload);
        }
        if operation == MobileWorkspaceFileOperation::WorkspaceGitAiReviewGenerate {
            return mobile_workspace_git_ai_review::start(self,client_id,request_id,request_type,payload);
        }
        let watch_reservation = if operation == MobileWorkspaceFileOperation::WorkspaceWatchStart {
            self.require_auth(client_id)?;
            Some(mobile_workspace_watch::reserve(client_id, require_string_key(payload, "watchId")?)?)
        } else { None };
        let runtime_store = self.runtime_store.clone();
        let runtime_dir = self.runtime_dir.clone();
        let payload = payload.clone();
        let inbox = self.inbox.clone();
        self.deferred_admission.schedule(
            super::deferred_admission::DeferredRequestClass::Bulk,
            request_type,
            Some(client_id),
            async move {
                let result = handle_mobile_workspace_file_request(
                    client_id,
                    runtime_store,
                    runtime_dir,
                    operation,
                    &payload,
                    inbox.clone(),
                    watch_reservation,
                )
                .await;
                let _ = inbox.send(ServerCommand::MobileWorkspaceFileFinished {
                    client_id,
                    request_id,
                    operation,
                    changed_workspace: changed_mobile_workspace(operation, &payload, &result),
                    result,
                });
            },
        )?;
        Ok(())
    }

    pub(super) fn handle_mobile_workspace_file_finished(
        &self,
        client_id: u64,
        request_id: i64,
        operation: MobileWorkspaceFileOperation,
        result: HostResult<Value>,
    ) {
        if operation == MobileWorkspaceFileOperation::WorkspaceGitHostedReviewBinding && result.is_ok() {
            self.broadcast_authenticated(super::event("linkedReviewsChanged",json!({})));
        }
        if operation == MobileWorkspaceFileOperation::WorkspaceGitOpenHostedReviewDiff {
            if let Ok(value) = &result {
                self.broadcast_workspace_tabs_changed(value["tab"]["workspaceId"].as_str());
            }
        }
        if !self.clients.contains_key(&client_id) {
            cleanup_orphaned_workspace_file_result(client_id, operation, &result);
            return;
        }
        let result = if matches!(operation,
            MobileWorkspaceFileOperation::WorkspaceLanguageStatus |
            MobileWorkspaceFileOperation::WorkspaceLanguageNavigate
        ) {
            mobile_workspace_language::validate_delivery(self, result)
        } else { result };
        let response = match &result {
            Ok(value) => ok_response(request_id, value.clone()),
            Err(error) => error_response(request_id, error),
        };
        if !self.try_client_write(client_id, response) {
            cleanup_orphaned_workspace_file_result(client_id, operation, &result);
        }
    }

    pub(super) fn handle_mobile_workspace_watch_changed(&self, root: &Path, generation: uuid::Uuid, filenames_changed: bool) {
        let Some((subscribers, failed)) = mobile_workspace_watch::notice(root, generation) else { return; };
        for (owner, workspace) in subscribers {
            if self.require_auth(owner).is_ok() {
                let _ = self.try_client_write(owner, crate::terminal_host::protocol::event(
                    "workspaceFilesChanged",
                    json!({ "workspaceId": workspace, "watchStopped": failed, "filenamesChanged": failed || filenames_changed }),
                ));
            }
        }
    }

    pub(super) fn stop_mobile_workspace_watch(&self, client_id: u64, payload: &Value) -> HostResult<Value> {
        self.require_auth(client_id)?;
        let id = require_string_key(payload, "watchId")?;
        if uuid::Uuid::parse_str(&id).is_err() {
            return Err(HostError::format("Invalid workspace watchId"));
        }
        mobile_workspace_watch::stop(client_id, &id);
        Ok(json!({}))
    }

    pub(super) fn stop_mobile_workspace_quick_open(&self, payload: &Value) -> HostResult<Value> {
        let session_id = require_string_key(payload, "sessionId")?;
        stop_workspace_quick_open_session(WorkspaceQuickOpenSession {
            id: session_id,
            indexed_file_count: 0,
        });
        Ok(json!({}))
    }
}

impl ServerActor {
    pub(super) fn cancel_mobile_workspace_content(&self, client_id: u64, payload: &Value) -> HostResult<Value> {
        self.require_auth(client_id)?;
        let id = require_string_key(payload, "sessionId")?;
        mobile_workspace_content_cursor::cancel(client_id, &id)
    }

    pub(super) fn disconnect_mobile_workspace_content(&self, client_id: u64) {
        mobile_workspace_watch::disconnect(client_id);
        mobile_workspace_language::disconnect(&self.runtime_dir, client_id);
        mobile_workspace_git_ai_review::disconnect(&self.runtime_dir, client_id);
        mobile_workspace_content_cursor::disconnect(client_id);
        mobile_workspace_filename_cursor::registry().disconnect(client_id);
        mobile_workspace_git_archive::disconnect(client_id);
        mobile_workspace_upload::disconnect(client_id);
    }

    pub(super) fn cancel_mobile_workspace_filename(&self, client_id: u64, payload: &Value) -> HostResult<Value> {
        self.require_auth(client_id)?;
        let id = require_string_key(payload, "sessionId")?;
        mobile_workspace_filename_cursor::registry().cancel(client_id, &id).map_err(filename_cursor_error)
    }

    pub(super) fn cancel_mobile_workspace_language(&self, client_id: u64, payload: &Value) -> HostResult<Value> {
        self.require_auth(client_id)?;
        mobile_workspace_language::cancel(&self.runtime_dir, client_id, payload)
    }

    pub(super) fn progress_mobile_git_ai_review(&self,client_id:u64,payload:&Value)->HostResult<Value>{
        self.require_auth(client_id)?;
        mobile_workspace_git_ai_review::progress(&self.runtime_dir,client_id,payload)
    }

    pub(super) fn cancel_mobile_git_ai_review(&self,client_id:u64,payload:&Value)->HostResult<Value>{
        self.require_auth(client_id)?;
        mobile_workspace_git_ai_review::cancel(&self.runtime_dir,client_id,payload)
    }
}

fn filename_cursor_error(error: mobile_workspace_filename_cursor::FilenameCursorError) -> HostError {
    use mobile_workspace_filename_cursor::FilenameCursorError;
    match error {
        FilenameCursorError::Workspace(error) => workspace_file_error(error),
        FilenameCursorError::State(message) => HostError::state(message),
    }
}

async fn handle_mobile_workspace_file_request(
    client_id: u64,
    runtime_store: RuntimeStore,
    runtime_dir: PathBuf,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
    inbox: tokio::sync::mpsc::UnboundedSender<ServerCommand>,
    watch_reservation: Option<mobile_workspace_watch::Reservation>,
) -> HostResult<Value> {
    let _git_write = if matches!(operation, MobileWorkspaceFileOperation::WorkspaceGitStage |
        MobileWorkspaceFileOperation::WorkspaceGitStageBatch | MobileWorkspaceFileOperation::WorkspaceGitPartialStageApply | MobileWorkspaceFileOperation::WorkspaceGitCommit |
        MobileWorkspaceFileOperation::WorkspaceGitScopeStageApply | MobileWorkspaceFileOperation::WorkspaceGitScopeCommitApply | MobileWorkspaceFileOperation::WorkspaceGitScopeGitlinkApply |
        MobileWorkspaceFileOperation::WorkspaceGitScopeBranchApply | MobileWorkspaceFileOperation::WorkspaceGitScopeSyncApply | MobileWorkspaceFileOperation::WorkspaceGitScopeStashApply | MobileWorkspaceFileOperation::WorkspaceGitScopeTagApply | MobileWorkspaceFileOperation::WorkspaceGitScopeIntegrateApply | MobileWorkspaceFileOperation::WorkspaceGitScopeRecoveryApply | MobileWorkspaceFileOperation::WorkspaceGitScopeRemoteTagApply |
        MobileWorkspaceFileOperation::WorkspaceGitSync | MobileWorkspaceFileOperation::WorkspaceGitStashSave |
        MobileWorkspaceFileOperation::WorkspaceGitStashApply | MobileWorkspaceFileOperation::WorkspaceGitDiscard |
        MobileWorkspaceFileOperation::WorkspaceGitIgnore |
        MobileWorkspaceFileOperation::WorkspaceGitStashDrop | MobileWorkspaceFileOperation::WorkspaceGitStashPop |
        MobileWorkspaceFileOperation::WorkspaceGitBranchMutate | MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply | MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply | MobileWorkspaceFileOperation::WorkspaceGitIntegrate) {
        Some(MOBILE_GIT_WRITE_LOCK.try_lock().map_err(|_| HostError::state("Another mobile Git operation is in progress; refresh before retrying"))?)
    } else { None };
    let _preview_write = _git_write.as_ref().map(|_| mobile_workspace_git_status_preview::WriteGuard::new());
    match operation {
        MobileWorkspaceFileOperation::WorkspaceWatchStart => {
            if payload.get("cwd").is_some() || payload.get("path").is_some() {
                return Err(HostError::format("Workspace watch accepts only a registered workspaceId"));
            }
            let workspace = workspace_for_mobile_file_request(&runtime_store, payload).await?;
            let roots = known_workspace_paths(&runtime_store).await?;
            let reservation = watch_reservation.ok_or_else(|| HostError::state("Workspace watch start unavailable"))?;
            spawn_blocking_workspace("Workspace file watch", move || {
                let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
                mobile_workspace_watch::start(&reservation, &workspace.id, root.canonical_path().to_path_buf(), inbox)
            }).await
        }
        MobileWorkspaceFileOperation::QuickOpenStart => {
            let workspace = workspace_for_mobile_file_request(&runtime_store, payload).await?;
            let root = mobile_workspace_file_root(&runtime_store, payload, &workspace).await?;
            let previous = payload.get("previousSessionId").and_then(Value::as_str)
                .and_then(|id| uuid::Uuid::parse_str(id).ok()).map(|id| id.to_string());
            spawn_blocking_workspace("Quick Open indexing", move || {
                refresh_workspace_quick_open_session_without_symlinks(
                    root,
                    DEFAULT_QUICK_OPEN_EXCLUDED_DIRECTORIES
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect(),
                    previous,
                )
                .map_err(workspace_file_error)
                .map(|(session, _)| {
                    json!({
                        "sessionId": session.id,
                        "indexedFileCount": session.indexed_file_count,
                    })
                })
            })
            .await
        }
        MobileWorkspaceFileOperation::QuickOpenSearch => {
            search_mobile_workspace_quick_open(payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceContentSearch => {
            let workspace = workspace_for_mobile_file_request(&runtime_store, payload).await?;
            let query = payload.get("query").and_then(Value::as_str)
                .ok_or_else(|| HostError::format("query must be a string"))?.to_owned();
            let case_sensitive = match payload.get("caseSensitive") {
                None => false,
                Some(Value::Bool(value)) => *value,
                _ => return Err(HostError::format("caseSensitive must be a boolean")),
            };
            let roots = known_workspace_paths(&runtime_store).await?;
            let _gate = MOBILE_CONTENT_SEARCH_GATE.try_lock()
                .map_err(|_| HostError::state("A workspace content search is already running; retry shortly"))?;
            spawn_blocking_workspace("Workspace content search", move || {
                let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
                let mut response = mobile_workspace_content_search::search(&root, &query, case_sensitive)?;
                response["workspaceId"] = json!(workspace.id);
                response["query"] = json!(query);
                response["caseSensitive"] = json!(case_sensitive);
                Ok(response)
            }).await
        }
        MobileWorkspaceFileOperation::WorkspaceContentStart => {
            let workspace = workspace_for_mobile_file_request(&runtime_store, payload).await?;
            let options = mobile_workspace_content_options::SearchOptions::from_payload(payload)?;
            let query = payload.get("query").and_then(Value::as_str)
                .ok_or_else(|| HostError::format("query must be a string"))?.to_owned();
            let case_sensitive = match payload.get("caseSensitive") {
                None => false,
                Some(Value::Bool(value)) => *value,
                _ => return Err(HostError::format("caseSensitive must be a boolean")),
            };
            let roots = known_workspace_paths(&runtime_store).await?;
            spawn_blocking_workspace("Workspace content cursor", move || {
                let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
                mobile_workspace_content_cursor::start(
                    client_id, workspace.id, workspace.path, root, &query, case_sensitive,
                    Some(&runtime_dir), &options,
                )
            }).await
        }
        MobileWorkspaceFileOperation::WorkspaceContentNext => {
            let workspace = workspace_for_mobile_file_request(&runtime_store, payload).await?;
            let id = require_string_key(payload, "sessionId")?;
            let page = payload.get("page").and_then(Value::as_u64)
                .and_then(|page| u32::try_from(page).ok())
                .ok_or_else(|| HostError::format("Invalid search page"))?;
            let _gate = MOBILE_CONTENT_SEARCH_GATE.try_lock()
                .map_err(|_| HostError::state("A workspace content search is already running; retry shortly"))?;
            spawn_blocking_workspace("Workspace content page", move || {
                mobile_workspace_content_cursor::next(client_id, &workspace.id, &workspace.path, &id, page)
            }).await
        }
        MobileWorkspaceFileOperation::WorkspaceFilenameStart => {
            let workspace = workspace_for_mobile_file_request(&runtime_store, payload).await?;
            let query = require_string_key(payload, "query")?;
            let show_hidden = match payload.get("showHidden") {
                None => false,
                Some(Value::Bool(value)) => *value,
                _ => return Err(HostError::format("showHidden must be a boolean")),
            };
            let roots = known_workspace_paths(&runtime_store).await?;
            let fresh = match payload.get("fresh") {
                None => false,
                Some(Value::Bool(value)) => *value,
                _ => return Err(HostError::format("fresh must be a boolean")),
            };
            spawn_blocking_workspace("Workspace filename search", move || {
                let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
                let registry = mobile_workspace_filename_cursor::registry();
                if fresh {
                    registry.start_with_policy(
                        client_id, workspace.id, workspace.path, root, &query, show_hidden, true,
                    )
                } else {
                    registry.start(client_id, workspace.id, workspace.path, root, &query, show_hidden)
                }.map_err(filename_cursor_error)
            }).await
        }
        MobileWorkspaceFileOperation::WorkspaceFilenameNext => {
            let workspace = workspace_for_mobile_file_request(&runtime_store, payload).await?;
            let id = require_string_key(payload, "sessionId")?;
            let page = payload.get("page").and_then(Value::as_u64)
                .and_then(|page| u32::try_from(page).ok())
                .ok_or_else(|| HostError::format("Invalid filename search page"))?;
            spawn_blocking_workspace("Workspace filename page", move || {
                mobile_workspace_filename_cursor::registry().next(
                    client_id, &workspace.id, &workspace.path, &id, page,
                ).map_err(filename_cursor_error)
            }).await
        }
        MobileWorkspaceFileOperation::WorkspaceDirectoryList => {
            list_mobile_workspace_directory(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceEntryDetails => {
            mobile_workspace_entry_details::handle(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceImagePreview => {
            read_mobile_workspace_image_preview(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceMediaPreview => {
            read_mobile_workspace_media_preview(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceFileRead => {
            read_mobile_workspace_file(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceLanguageStatus => {
            Err(HostError::state("Language navigation status must be admitted by the Host"))
        }
        MobileWorkspaceFileOperation::WorkspaceLanguageNavigate => {
            Err(HostError::state("Language navigation must be admitted by the Host"))
        }
        MobileWorkspaceFileOperation::WorkspaceFileWrite => {
            write_mobile_workspace_text(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceDirectoryCreate => {
            create_mobile_workspace_directory(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceFileCreate => {
            create_mobile_workspace_text(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceUploadReview |
        MobileWorkspaceFileOperation::WorkspaceUploadStart |
        MobileWorkspaceFileOperation::WorkspaceUploadChunk |
        MobileWorkspaceFileOperation::WorkspaceUploadComplete |
        MobileWorkspaceFileOperation::WorkspaceUploadCancel => {
            mobile_workspace_upload::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceZipInspect |
        MobileWorkspaceFileOperation::WorkspaceZipReview |
        MobileWorkspaceFileOperation::WorkspaceZipExtract |
        MobileWorkspaceFileOperation::WorkspaceZipCreateReview |
        MobileWorkspaceFileOperation::WorkspaceZipCreate => {
            mobile_workspace_zip::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceFileRename => {
            rename_mobile_workspace_text(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceRegularRenameReview |
        MobileWorkspaceFileOperation::WorkspaceRegularRename |
        MobileWorkspaceFileOperation::WorkspaceRegularMoveSelect |
        MobileWorkspaceFileOperation::WorkspaceRegularMoveReview |
        MobileWorkspaceFileOperation::WorkspaceRegularMove |
        MobileWorkspaceFileOperation::WorkspaceRegularCopySelect |
        MobileWorkspaceFileOperation::WorkspaceRegularCopyReview |
        MobileWorkspaceFileOperation::WorkspaceRegularCopy => {
            mobile_workspace_regular_rename::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceDirectoryRelocateSelect |
        MobileWorkspaceFileOperation::WorkspaceDirectoryRelocateReview |
        MobileWorkspaceFileOperation::WorkspaceDirectoryRelocate => {
            mobile_workspace_directory_relocate::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceDirectoryCopySelect |
        MobileWorkspaceFileOperation::WorkspaceDirectoryCopyReview |
        MobileWorkspaceFileOperation::WorkspaceDirectoryCopy => {
            mobile_workspace_directory_relocate::handle_copy(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceNativeTrashReview |
        MobileWorkspaceFileOperation::WorkspaceNativeTrashMove |
        MobileWorkspaceFileOperation::WorkspaceNativeTrashList |
        MobileWorkspaceFileOperation::WorkspaceNativeTrashRestore => {
            mobile_workspace_directory_relocate::handle_trash(&runtime_store, &runtime_dir, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceFileMove => {
            move_mobile_workspace_text(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceFileTrash => {
            trash_mobile_workspace_text(&runtime_store, &runtime_dir, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceTrashList => {
            list_mobile_workspace_trash(&runtime_store, &runtime_dir, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceTrashRestore => {
            restore_mobile_workspace_trash(&runtime_store, &runtime_dir, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceFileDiff => {
            read_mobile_workspace_diff(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitStatus => {
            read_mobile_workspace_git_status(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeStatus | MobileWorkspaceFileOperation::WorkspaceGitScopePatch => {
            mobile_workspace_git_scope::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeStageReview | MobileWorkspaceFileOperation::WorkspaceGitScopeStageApply |
        MobileWorkspaceFileOperation::WorkspaceGitScopeGitlinkReview | MobileWorkspaceFileOperation::WorkspaceGitScopeGitlinkApply |
        MobileWorkspaceFileOperation::WorkspaceGitScopeCommitPreview | MobileWorkspaceFileOperation::WorkspaceGitScopeCommitPatch |
        MobileWorkspaceFileOperation::WorkspaceGitScopeCommitApply => {
            mobile_workspace_git_scope::write::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeBranchReview | MobileWorkspaceFileOperation::WorkspaceGitScopeBranchApply => {
            mobile_workspace_git_scope::branches::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeSyncReview | MobileWorkspaceFileOperation::WorkspaceGitScopeSyncApply => {
            mobile_workspace_git_scope::sync::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeStashList | MobileWorkspaceFileOperation::WorkspaceGitScopeStashPreview |
        MobileWorkspaceFileOperation::WorkspaceGitScopeStashReview | MobileWorkspaceFileOperation::WorkspaceGitScopeStashApply => {
            mobile_workspace_git_scope::stash::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeTagList | MobileWorkspaceFileOperation::WorkspaceGitScopeTagReview |
        MobileWorkspaceFileOperation::WorkspaceGitScopeTagApply => {
            mobile_workspace_git_scope::tags::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeRemoteTagList | MobileWorkspaceFileOperation::WorkspaceGitScopeRemoteTagReview |
        MobileWorkspaceFileOperation::WorkspaceGitScopeRemoteTagApply => {
            mobile_workspace_git_scope::tags::remote_tags::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeIntegrateTargets | MobileWorkspaceFileOperation::WorkspaceGitScopeIntegrateReview |
        MobileWorkspaceFileOperation::WorkspaceGitScopeIntegrateApply => {
            mobile_workspace_git_scope::integrate::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeRecoveryState | MobileWorkspaceFileOperation::WorkspaceGitScopeRecoveryReview |
        MobileWorkspaceFileOperation::WorkspaceGitScopeRecoveryApply => {
            mobile_workspace_git_scope::integrate::recovery::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitScopeHistory |
        MobileWorkspaceFileOperation::WorkspaceGitScopeRevisionFiles |
        MobileWorkspaceFileOperation::WorkspaceGitScopeFileHistory |
        MobileWorkspaceFileOperation::WorkspaceGitScopeBlame |
        MobileWorkspaceFileOperation::WorkspaceGitScopeRemoteStatus |
        MobileWorkspaceFileOperation::WorkspaceGitScopeRevisionPatch => {
            mobile_workspace_git_scope::history::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitStage => {
            update_mobile_workspace_git_stage(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitStageBatch => {
            update_mobile_workspace_git_stage_batch(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitHostedReviewCommentPage => {
            mobile_workspace_git_hosted_reviews::read_comment_page(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitHostedReviewTask => {
            mobile_workspace_git_hosted_reviews::toggle_task(&runtime_store,payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitHostedReviewComment => {
            mobile_workspace_git_hosted_reviews::write_comment(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitHostedReviewContent => {
            mobile_workspace_git_hosted_reviews::read_content(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitHostedReviewBinding => {
            mobile_workspace_git_hosted_reviews::set_binding(&runtime_store,payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitHostedReviews => {
            mobile_workspace_git_hosted_reviews::read(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitPartialStageReview | MobileWorkspaceFileOperation::WorkspaceGitPartialStageApply => {
            mobile_workspace_git_partial_stage::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitDiscardReview | MobileWorkspaceFileOperation::WorkspaceGitDiscard => {
            mobile_workspace_git_discard::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitIgnoreReview | MobileWorkspaceFileOperation::WorkspaceGitIgnore => {
            mobile_workspace_git_ignore::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitBranchList | MobileWorkspaceFileOperation::WorkspaceGitBranchMutate | MobileWorkspaceFileOperation::WorkspaceGitBranchWorkspace => {
            mobile_workspace_git_branches::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteReview | MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply => {
            mobile_workspace_git_branch_remote::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitRemoteCheckoutReview => {
            mobile_workspace_git_remote_checkout::review(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitCheckoutState | MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply => {
            mobile_workspace_git_checkout::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitIntegrateState | MobileWorkspaceFileOperation::WorkspaceGitIntegrate => {
            mobile_workspace_git_integrate::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitStashList | MobileWorkspaceFileOperation::WorkspaceGitStashPreview | MobileWorkspaceFileOperation::WorkspaceGitStashSave | MobileWorkspaceFileOperation::WorkspaceGitStashApply |
        MobileWorkspaceFileOperation::WorkspaceGitStashDrop | MobileWorkspaceFileOperation::WorkspaceGitStashPop => {
            mobile_workspace_git_stash::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitCommitPreview | MobileWorkspaceFileOperation::WorkspaceGitCommitPatch | MobileWorkspaceFileOperation::WorkspaceGitCommitMessage | MobileWorkspaceFileOperation::WorkspaceGitCommit => {
            mobile_reviewed_git_commit(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitSyncState | MobileWorkspaceFileOperation::WorkspaceGitSync => {
            mobile_workspace_git_sync::handle(&runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitArchiveStart |
        MobileWorkspaceFileOperation::WorkspaceGitArchiveRead |
        MobileWorkspaceFileOperation::WorkspaceGitArchiveRelease => {
            mobile_workspace_git_archive::handle(client_id, &runtime_store, operation, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitHistory => {
            read_mobile_workspace_git_history(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitFileHistory => {
            mobile_workspace_git_file_history::read(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitFileCompare => {
            mobile_workspace_git_file_compare::read(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitBlame => {
            mobile_workspace_git_blame::read(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitOpenHostedReviewDiff => {
            mobile_workspace_git_hosted_reviews::open_native_diff(&runtime_store,payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitRetainedReviewDiff => {
            mobile_workspace_git_retained_review::read(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitCompare => {
            read_mobile_workspace_git_comparison(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitRevisionPatch => {
            read_mobile_workspace_git_revision_patch(&runtime_store, payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitAiReviewPrepare => {
            mobile_workspace_git_ai_review::handle_prepare(&runtime_store,payload).await
        }
        MobileWorkspaceFileOperation::WorkspaceGitAiReviewGenerate => {
            Err(HostError::state("AI review generation requires a live authenticated request."))
        }
        MobileWorkspaceFileOperation::PromptAttachmentRead => {
            read_mobile_prompt_attachment(runtime_dir, payload).await
        }
    }
}

fn cleanup_orphaned_workspace_file_result(
    client_id: u64,
    operation: MobileWorkspaceFileOperation,
    result: &HostResult<Value>,
) {
    if operation == MobileWorkspaceFileOperation::WorkspaceWatchStart {
        if let Some(id) = result.as_ref().ok().and_then(|value| value["watchId"].as_str()) {
            mobile_workspace_watch::stop(client_id, id);
        }
        return;
    }
    if operation == MobileWorkspaceFileOperation::WorkspaceUploadStart {
        if let Some(id) = result.as_ref().ok().and_then(|value| value["uploadId"].as_str()) {
            mobile_workspace_upload::release(client_id, id);
        }
        return;
    }
    if matches!(operation, MobileWorkspaceFileOperation::WorkspaceContentStart |
        MobileWorkspaceFileOperation::WorkspaceContentNext) {
        if let Some(id) = result.as_ref().ok().and_then(|value| value.get("sessionId")).and_then(Value::as_str) {
            let _ = mobile_workspace_content_cursor::cancel(client_id, id);
        }
        return;
    }
    if matches!(operation, MobileWorkspaceFileOperation::WorkspaceFilenameStart |
        MobileWorkspaceFileOperation::WorkspaceFilenameNext) {
        if let Some(id) = result.as_ref().ok().and_then(|value| value.get("sessionId")).and_then(Value::as_str) {
            let _ = mobile_workspace_filename_cursor::registry().cancel(client_id, id);
        }
        return;
    }
    if operation == MobileWorkspaceFileOperation::WorkspaceGitArchiveStart {
        if let Some(id) = result.as_ref().ok().and_then(|value| value["archiveId"].as_str()) {
            mobile_workspace_git_archive::release(client_id, id);
        }
        return;
    }
    if operation != MobileWorkspaceFileOperation::QuickOpenStart {
        return;
    }
    if let Some(session_id) = result
        .as_ref()
        .ok()
        .and_then(|value| value.get("sessionId"))
        .and_then(Value::as_str)
    {
        stop_workspace_quick_open_session(WorkspaceQuickOpenSession {
            id: session_id.to_string(),
            indexed_file_count: 0,
        });
    }
}

async fn search_mobile_workspace_quick_open(payload: &Value) -> HostResult<Value> {
    let session_id = require_string_key(payload, "sessionId")?;
    let indexed_file_count = payload
        .get("indexedFileCount")
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(0);
    let query = optional_string_key(payload, "query").unwrap_or_default();
    let limit = payload
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(20)
        .min(100);
    spawn_blocking_workspace("Quick Open search", move || {
        search_workspace_quick_open_session(
            WorkspaceQuickOpenSession {
                id: session_id,
                indexed_file_count,
            },
            query,
            limit,
            false,
        )
        .map_err(workspace_file_error)
        .map(|matches| {
            json!({
                "items": matches.into_iter().map(|item| json!({
                    "relativePath": item.relative_path,
                    "score": item.score,
                })).collect::<Vec<_>>(),
            })
        })
    })
    .await
}

async fn list_mobile_workspace_directory(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let directory = optional_string_key(payload, "relativePath").unwrap_or_default();
    let offset = payload
        .get("offset")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(0);
    let limit = payload
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(100);
    let show_hidden = payload.get("showHidden") == Some(&Value::Bool(true));
    let view = match payload.get("view") {
        None => WorkspaceDirectoryView::default(),
        Some(raw) => serde_json::from_value::<WorkspaceDirectoryView>(raw.clone())
            .map_err(|_| HostError::state("Invalid directory view"))?,
    };
    view.validate().map_err(workspace_file_error)?;
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Workspace directory listing", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let page =
            list_workspace_directory_view_from_root(&root, &directory, offset, limit, show_hidden, &view)
                .map_err(workspace_file_error)?;
        Ok(json!({
            "items": page.entries.iter().map(|entry| json!({
                "name": entry.name,
                "relativePath": entry.relative_path,
                "isDirectory": entry.is_directory,
                "sizeBytes": entry.size_bytes,
                "modifiedAtMs": entry.modified_at_ms,
            })).collect::<Vec<_>>(),
            "hasMore": page.has_more,
            "nextOffset": offset + page.entries.len(),
            "view": view,
        }))
    })
    .await
}

async fn create_mobile_workspace_directory(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let directory = payload.get("relativeDirectory").and_then(Value::as_str)
        .ok_or_else(|| HostError::format("Relative directory must be a string"))?
        .to_owned();
    let name = require_string_key(payload, "name")?;
    if directory.len() > 4096 || name.len() > 255 {
        return Err(HostError::format("Directory path or name exceeds the limit"));
    }
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Create workspace directory", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let path = create_workspace_directory_from_root(&root, &directory, &name)
            .map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_directory_exists",
                        error.to_string(),
                        json!({"relativeDirectory": directory, "name": name}),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        Ok(json!({"relativePath": path}))
    })
    .await
}

async fn create_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    let text = payload
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("New file text must be a string"))?
        .to_string();
    if text.len() > MAX_REMOTE_EDIT_BYTES {
        return Err(HostError::state(
            "New mobile text files are limited to 256 KiB",
        ));
    }
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Create workspace text file", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let result = create_workspace_text_from_root(&root, &path, &text).map_err(|error| {
            if error.kind == WorkspaceFileErrorKind::Conflict {
                HostError::conflict(
                    "mobile_workspace_file_exists",
                    error.to_string(),
                    json!({ "relativePath": path }),
                )
            } else {
                workspace_file_error(error)
            }
        })?;
        Ok(json!({
            "relativePath": path,
            "sha256": result.sha256,
            "sizeBytes": result.size_bytes,
        }))
    })
    .await
}

async fn rename_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let old_path = require_string_key(payload, "relativePath")?;
    let new_name = require_string_key(payload, "newName")?;
    let expected_sha256 = require_string_key(payload, "expectedSha256")?;
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Workspace text rename", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let updated_path =
            rename_workspace_text_from_root(&root, &old_path, &new_name, &expected_sha256)
                .map_err(|error| {
                    if error.kind == WorkspaceFileErrorKind::Conflict {
                        HostError::conflict(
                            "mobile_workspace_file_rename_conflict",
                            error.to_string(),
                            json!({ "relativePath": old_path, "newName": new_name }),
                        )
                    } else {
                        workspace_file_error(error)
                    }
                })?;
        Ok(json!({"relativePath": updated_path}))
    })
    .await
}

async fn move_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    // The empty string intentionally represents the workspace root.
    let destination = payload
        .get("destinationDirectory")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("destinationDirectory must be a string"))?
        .to_string();
    let expected_sha256 = require_string_key(payload, "expectedSha256")?;
    let known_roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Mobile workspace text move", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, known_roots)?;
        let moved = move_workspace_text_from_root(&root, &path, &destination, &expected_sha256)
            .map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_file_move_conflict",
                        error.to_string(),
                        json!({"relativePath": path, "destinationDirectory": destination}),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        Ok(json!({"relativePath": moved}))
    })
    .await
}

async fn trash_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    runtime_dir: &Path,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    let sha256 = require_string_key(payload, "expectedSha256")?;
    let roots = known_workspace_paths(runtime_store).await?;
    let runtime_dir = runtime_dir.to_path_buf();
    spawn_blocking_workspace("Move mobile file to trash", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let trash = open_workspace_text_trash(&runtime_dir, &workspace.id, &root)
            .map_err(workspace_file_error)?;
        let item =
            move_workspace_text_to_trash(&root, &trash, &path, &sha256).map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_trash_conflict",
                        error.to_string(),
                        json!({ "relativePath": path }),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        serde_json::to_value(item)
            .map_err(|error| HostError::state(format!("Cannot serialize trash entry: {error}")))
    })
    .await
}

async fn list_mobile_workspace_trash(
    runtime_store: &RuntimeStore,
    runtime_dir: &Path,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let roots = known_workspace_paths(runtime_store).await?;
    let runtime_dir = runtime_dir.to_path_buf();
    spawn_blocking_workspace("List mobile workspace trash", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let trash = open_workspace_text_trash(&runtime_dir, &workspace.id, &root)
            .map_err(workspace_file_error)?;
        let items = list_workspace_text_trash(&trash).map_err(workspace_file_error)?;
        Ok(json!({ "items": items, "limit": 64, "capacityBytes": 16 * 1024 * 1024 }))
    })
    .await
}

async fn restore_mobile_workspace_trash(
    runtime_store: &RuntimeStore,
    runtime_dir: &Path,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let trash_id = require_string_key(payload, "trashId")?;
    let roots = known_workspace_paths(runtime_store).await?;
    let runtime_dir = runtime_dir.to_path_buf();
    spawn_blocking_workspace("Restore mobile workspace text", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let trash = open_workspace_text_trash(&runtime_dir, &workspace.id, &root)
            .map_err(workspace_file_error)?;
        let path =
            restore_workspace_text_from_trash(&root, &trash, &trash_id).map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_trash_restore_conflict",
                        error.to_string(),
                        json!({ "trashId": trash_id }),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        Ok(json!({ "relativePath": path }))
    })
    .await
}

async fn write_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    let expected_sha256 = require_string_key(payload, "expectedSha256")?;
    // Empty content is valid when clearing an existing text file.
    let new_text = payload
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("Text content must be a string"))?
        .to_string();
    if new_text.len() > MAX_REMOTE_EDIT_BYTES {
        return Err(HostError::state("Mobile edits are limited to 256 KiB"));
    }
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Workspace text save", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let written = write_workspace_text_from_root(&root, &path, &expected_sha256, &new_text)
            .map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_file_changed",
                        error.to_string(),
                        json!({ "relativePath": path }),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        mobile_workspace_content_index::note_written_path(root.canonical_path(), &path);
        Ok(json!({
            "relativePath": path,
            "sha256": written.sha256,
            "sizeBytes": written.size_bytes,
        }))
    })
    .await
}

/// Bound the total Host decode workload across all paired devices. Busy
/// requests fail rather than creating an unbounded queue of image buffers.
static IMAGE_PREVIEW_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

async fn read_mobile_workspace_image_preview(
    store: &RuntimeStore, payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    if path.len() > 4096 || path.contains('\\') ||
        path.split('/').any(|p| p.is_empty() || p == "." || p == "..") ||
        Path::new(&path).is_absolute() || payload.get("cwd").is_some() {
        return Err(HostError::format("Invalid image preview path"));
    }
    let size = payload.get("sizeBytes").and_then(Value::as_u64)
        .ok_or_else(|| HostError::format("Image size is required"))?;
    let modified = match payload.get("modifiedAtMs") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_u64().ok_or_else(|| HostError::format("Invalid image modification time"))?),
    };
    let edge = payload.get("maxEdge").and_then(Value::as_u64)
        .filter(|edge| matches!(edge, 192 | 768))
        .ok_or_else(|| HostError::format("Invalid preview dimensions"))? as u32;
    let roots = known_workspace_paths(store).await?;
    let permit = IMAGE_PREVIEW_SLOTS.try_acquire()
        .map_err(|_| HostError::state("Image preview busy"))?;
    spawn_blocking_workspace("Workspace image preview", move || {
        let _permit = permit;
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&root, &roots, &path, "")?;
        let result = alera_core::workspace_files::preview_workspace_image(&root, &path, size, modified, edge)
            .map_err(workspace_file_error)?;
        Ok(json!({
            "workspaceId": workspace.id,
            "relativePath": path,
            "sizeBytes": size,
            "modifiedAtMs": result.modified_at_ms,
            "width": result.width,
            "height": result.height,
            "previewWidth": result.preview_width,
            "previewHeight": result.preview_height,
            "mimeType": result.mime_type,
            "previewMimeType": "image/png",
            "bytesBase64": STANDARD.encode(result.bytes),
        }))
    }).await
}

async fn read_mobile_workspace_media_preview(
    store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    if path.len() > 4096 || path.chars().any(|c| c.is_control() || c == '\\' || c == ':') ||
        path.split('/').any(|p| p.is_empty() || p == "." || p == "..") ||
        Path::new(&path).is_absolute() || payload.get("cwd").is_some() {
        return Err(HostError::format("Invalid media preview path"));
    }
    let size = payload.get("sizeBytes").and_then(Value::as_u64)
        .filter(|size| *size > 0 && *size <= alera_core::workspace_files::MAX_MEDIA_SOURCE_BYTES)
        .ok_or_else(|| HostError::format("Media preview size exceeds limit"))?;
    let modified = match payload.get("modifiedAtMs") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_u64().ok_or_else(|| HostError::format("Invalid media modification time"))?),
    };
    let edge = payload.get("maxEdge").and_then(Value::as_u64)
        .filter(|edge| matches!(edge, 0 | 192 | 384))
        .ok_or_else(|| HostError::format("Invalid media preview dimensions"))? as u32;
    let roots = known_workspace_paths(store).await?;
    let permit = IMAGE_PREVIEW_SLOTS.try_acquire()
        .map_err(|_| HostError::state("Media preview busy"))?;
    spawn_blocking_workspace("Workspace media preview", move || {
        let _permit = permit;
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&root, &roots, &path, "")?;
        let tools = alera_core::workspace_files::WorkspaceMediaTools::discover()
            .ok_or_else(|| HostError::state("Host FFmpeg/FFprobe media tools are unavailable"))?;
        let result = alera_core::workspace_files::preview_workspace_media(
            &tools, &root, &path, size, modified, edge,
        ).map_err(workspace_file_error)?;
        let thumbnail = result.frame.map(|frame| json!({
            "previewWidth": frame.width,
            "previewHeight": frame.height,
            "previewMimeType": "image/png",
            "bytesBase64": STANDARD.encode(frame.bytes),
        }));
        Ok(json!({
            "workspaceId": workspace.id,
            "relativePath": path,
            "sizeBytes": size,
            "modifiedAtMs": result.modified_at_ms,
            "mimeType": result.mime_type,
            "durationMs": result.duration_ms,
            "width": result.width,
            "height": result.height,
            "videoCodec": result.video_codec,
            "audioCodec": result.audio_codec,
            "sampleRate": result.sample_rate,
            "channels": result.channels,
            "thumbnail": thumbnail,
        }))
    }).await
}

async fn read_mobile_workspace_file(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let requested_path = require_string_key(payload, "relativePath")?;
    let candidate_root =
        optional_string_key(payload, "cwd").unwrap_or_else(|| workspace.path.clone());
    let known_roots = known_workspace_paths(runtime_store).await?;
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let length = payload
        .get("length")
        .and_then(Value::as_u64)
        .unwrap_or(alera_core::workspace_files::MAX_REMOTE_READ_BYTES);
    spawn_blocking_workspace("Workspace file read", move || {
        let (root, relative_path) = if Path::new(&requested_path).is_absolute() {
            absolute_workspace_file_target(&requested_path, known_roots)?
        } else {
            (
                open_validated_mobile_workspace_root(&candidate_root, known_roots)?,
                requested_path,
            )
        };
        let range = read_workspace_file_range_from_root(&root, &relative_path, offset, length)
            .map_err(workspace_file_error)?;
        Ok(workspace_range_response(relative_path, range))
    })
    .await
}

const MAX_MOBILE_GIT_DIFF_BYTES: usize = 512 * 1024;

// A non-truncated textual patch can never fit this many context lines and
// still omit more source: each context line costs at least its patch prefix.
// Do not accept an arbitrary context size from the phone.
const MOBILE_GIT_FULL_CONTEXT_LINES: u32 = MAX_MOBILE_GIT_DIFF_BYTES as u32;

fn mobile_git_full_context(payload: &Value) -> HostResult<bool> {
    match payload.get("fullContext") {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        _ => Err(HostError::format("fullContext must be a boolean.")),
    }
}

fn mobile_git_diff_options(relative_path: &str, full_context: bool) -> DiffOptions {
    let mut options = DiffOptions::new();
    options.pathspec(relative_path).disable_pathspec_match(true);
    if full_context {
        options.context_lines(MOBILE_GIT_FULL_CONTEXT_LINES);
    }
    options
}

// The full-context request is still scoped to a single exact changed path.
// A directory/pathspec must not expand into other files' contents.
fn validate_mobile_full_context_deltas(
    diff: &git2::Diff<'_>,
    path: &Path,
    full_context: bool,
) -> HostResult<()> {
    if full_context
        && diff.deltas().any(|delta| {
            delta.old_file().path() != Some(path) && delta.new_file().path() != Some(path)
        })
    {
        return Err(HostError::state(
            "Full-file context requires one exact file path.",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MobileGitDiffArea {
    Staged,
    Unstaged,
    Untracked,
}

impl MobileGitDiffArea {
    fn from_payload(payload: &Value) -> HostResult<Option<Self>> {
        match payload.get("area") {
            None => Ok(None),
            Some(Value::String(area)) if area == "staged" => Ok(Some(Self::Staged)),
            Some(Value::String(area)) if area == "unstaged" => Ok(Some(Self::Unstaged)),
            Some(Value::String(area)) if area == "untracked" => Ok(Some(Self::Untracked)),
            _ => Err(HostError::format("Invalid Git diff area.")),
        }
    }

    fn wire_name(self) -> &'static str {
        match self {
            Self::Staged => "staged",
            Self::Unstaged => "unstaged",
            Self::Untracked => "untracked",
        }
    }
}

async fn read_mobile_workspace_diff(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let requested_path = require_string_key(payload, "relativePath")?;
    let full_context = mobile_git_full_context(payload)?;
    let area = MobileGitDiffArea::from_payload(payload)?;
    let snapshot = mobile_workspace_git_diff_snapshot::Request::from_payload(payload)?;
    let known_roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace Git diff", move || {
        let root = open_mobile_git_read_root(&workspace.path, known_roots)?;
        let result = workspace_git_patch_scoped(root.canonical_path(), &requested_path, full_context, area)?;
        snapshot.response(json!({"workspaceId":workspace.id,"projectId":workspace.project_id,
            "instanceId":workspace.instance_id}), root.canonical_path(), result)
    })
    .await
}

#[cfg(test)]
fn workspace_git_patch(root: &Path, relative_path: &str) -> HostResult<Value> {
    workspace_git_patch_with_context(root, relative_path, false)
}

#[cfg(test)]
fn workspace_git_patch_with_context(
    root: &Path,
    relative_path: &str,
    full_context: bool,
) -> HostResult<Value> {
    workspace_git_patch_scoped(root, relative_path, full_context, None)
}

fn workspace_git_patch_scoped(
    root: &Path,
    relative_path: &str,
    full_context: bool,
    area: Option<MobileGitDiffArea>,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || is_protected_workspace_path(path)
    {
        return Err(HostError::state("Workspace Git diff path is invalid."));
    }
    let requested = root.join(path);
    if requested.exists() {
        let canonical = dunce::canonicalize(&requested)
            .map_err(|_| HostError::state("Workspace Git diff path is unavailable."))?;
        if !canonical.starts_with(root) {
            return Err(HostError::state(
                "Workspace Git diff cannot leave the workspace.",
            ));
        }
    }
    let repo = Repository::open(root)
        .map_err(|_| HostError::state("Workspace is not a Git repository."))?;
    let actual_root = repo
        .workdir()
        .and_then(|directory| dunce::canonicalize(directory).ok())
        .ok_or_else(|| HostError::state("Workspace Git worktree is unavailable."))?;
    if actual_root != root {
        return Err(HostError::state(
            "Workspace Git root is not the selected workspace.",
        ));
    }
    workspace_git_patch_in_repository(&repo, relative_path, full_context, area)
}

fn workspace_git_patch_in_repository(
    repo: &Repository,
    relative_path: &str,
    full_context: bool,
    area: Option<MobileGitDiffArea>,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    let mut options = mobile_git_diff_options(relative_path, full_context);
    // Preserve the original HEAD-to-worktree request for older phones.
    let tree = match area {
        None | Some(MobileGitDiffArea::Staged) => match repo.head() {
            Ok(head) => Some(head.peel_to_tree().map_err(|_| {
                HostError::state("Workspace has no Git HEAD to compare.")
            })?),
            Err(error) if area == Some(MobileGitDiffArea::Staged)
                && error.code() == git2::ErrorCode::UnbornBranch => None,
            Err(_) => return Err(HostError::state("Workspace has no Git HEAD to compare.")),
        },
        _ => None,
    };
    let diff = match area {
        None => repo.diff_tree_to_workdir_with_index(tree.as_ref(), Some(&mut options)),
        Some(MobileGitDiffArea::Staged) => {
            repo.diff_tree_to_index(tree.as_ref(), None, Some(&mut options))
        }
        Some(MobileGitDiffArea::Unstaged) => {
            repo.diff_index_to_workdir(None, Some(&mut options))
        }
        Some(MobileGitDiffArea::Untracked) => {
            options.include_untracked(true).show_untracked_content(true);
            repo.diff_index_to_workdir(None, Some(&mut options))
        }
    }
    .map_err(|error| HostError::state(format!("Git diff failed: {error}")))?;
    validate_mobile_full_context_deltas(&diff, path, full_context || area.is_some())?;
    let (patch, truncated) = mobile_workspace_git_patch_budget::print(&diff, MAX_MOBILE_GIT_DIFF_BYTES, |delta| {
        area != Some(MobileGitDiffArea::Untracked) || delta.status() == git2::Delta::Untracked
    })
    .map_err(|error| HostError::state(format!("Git diff failed: {error}")))?;
    let mut response = json!({
        "relativePath": relative_path,
        "patch": String::from_utf8_lossy(&patch),
        "truncated": truncated,
        "fullContext": full_context,
    });
    if let Some(area) = area {
        response["area"] = json!(area.wire_name());
    }
    Ok(response)
}

const MAX_MOBILE_GIT_STATUS_ITEMS: usize = 200;
// A phone accepts no more than the constant above. A client with room for a
// longer list asks for it with `maxItems`.
const MAX_REQUESTED_GIT_STATUS_ITEMS: u64 = 5000;

fn mobile_git_status_limit(payload: &Value) -> HostResult<usize> {
    match payload.get("maxItems") {
        None => Ok(MAX_MOBILE_GIT_STATUS_ITEMS),
        Some(value) => value
            .as_u64()
            .filter(|limit| (1..=MAX_REQUESTED_GIT_STATUS_ITEMS).contains(limit))
            .and_then(|limit| usize::try_from(limit).ok())
            .ok_or_else(|| HostError::format("Invalid Git status limit.")),
    }
}

async fn read_mobile_workspace_git_status(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let known_roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    let payload = payload.clone();
    let preview_scope = match payload.get("statusScope") {
        None => None,
        Some(Value::String(scope)) if scope == "index" || scope == "preview" => Some(scope.clone()),
        _ => return Err(HostError::format("Invalid Git status scope.")),
    };
    if preview_scope.is_some() && payload["listDeltaV1"] == true {
        return Err(HostError::format("Git status preview does not support list deltas."));
    }
    let limit = mobile_git_status_limit(&payload)?;
    let default_limit = limit == MAX_MOBILE_GIT_STATUS_ITEMS;
    if !default_limit && (preview_scope.is_some() || payload["listDeltaV1"] == true) {
        return Err(HostError::format("A Git status limit needs a complete read."));
    }
    // Only explicit initial reads may join a group. Fresh requests (including
    // manual refresh and mutation review) bypass the admission window.
    let batch_key = if preview_scope.is_none()
        && default_limit
        && payload["initialStatusBatchV1"] == true
    {
        Some(mobile_workspace_git_status_batch::Key::new(
            workspace.id.clone(), workspace.project_id.clone(),
            workspace.instance_id.clone(), workspace.path.clone(), known_roots.clone(),
        ))
    } else {
        None
    };
    let workspace_id = workspace.id.clone();
    let project_id = workspace.project_id.clone();
    let instance_id = workspace.instance_id.clone();
    let read = move || async move { spawn_blocking_workspace("Workspace Git status", move || {
        let root = open_mobile_git_read_root(&workspace.path, known_roots)?;
        let repo = open_mobile_git_repository(root.canonical_path())?;
        let scope = json!(["status",workspace.id,workspace.project_id,workspace.instance_id,root.canonical_path()]).to_string();
        let key = mobile_workspace_git_status_preview::Key::new(root.canonical_path(), scope.clone());
        // Only the explicit presentation request may reuse a recent result.
        // Normal status requests always read the full repository.
        if preview_scope.as_deref() == Some("preview") {
            if let Some(mut result) = mobile_workspace_git_status_preview::lookup(&key) {
                result["workspaceId"] = json!(workspace.id);
                result["statusScope"] = json!("recent");
                return Ok((result, scope));
            }
        }
        let scan_token = if preview_scope.is_none() && default_limit {
            mobile_workspace_git_status_preview::begin_scan()
        } else {
            None
        };
        let mut result = if preview_scope.is_some() {
            workspace_git_status_index_preview(&repo)?
        } else {
            workspace_git_status_with_limit(&repo, false, limit)?
        };
        result["detachedHead"]=json!(repo.head_detached().unwrap_or(false));
        result["checkoutSupported"]=json!(true);
        if preview_scope.is_some() {
            result["workspaceId"] = json!(workspace.id);
            result["statusScope"] = json!("index");
            return Ok((result, scope));
        }
        if default_limit {
            mobile_workspace_git_status_preview::remember(key, scan_token, &result);
        }
        Ok((result, scope))
    }).await };
    let (mut result, scope) = if let Some(key) = batch_key {
        mobile_workspace_git_status_batch::read(key, read).await?
    } else {
        read().await?
    };
    // Delta receipts are generated separately for each client and base.
    if payload["listDeltaV1"] == true {
        result["workspaceId"] = json!(workspace_id);
        result["projectId"] = json!(project_id);
        result["instanceId"] = json!(instance_id);
        return Ok(mobile_workspace_git_list_delta::response(scope, &payload, result, "relativePath"));
    }
    Ok(result)
}

#[cfg(test)]
fn workspace_git_status(root: &Path) -> HostResult<Value> {
    let repo = open_mobile_git_repository(root)?;
    workspace_git_status_in_repository(&repo, false)
}

fn workspace_git_status_in_repository(repo: &Repository, exclude_submodules: bool) -> HostResult<Value> {
    workspace_git_status_with_limit(repo, exclude_submodules, MAX_MOBILE_GIT_STATUS_ITEMS)
}

fn workspace_git_status_with_limit(
    repo: &Repository,
    exclude_submodules: bool,
    limit: usize,
) -> HostResult<Value> {
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .exclude_submodules(exclude_submodules)
        .include_ignored(false)
        .include_unmodified(false);
    collect_mobile_git_status(repo, &mut options, limit)
}

// A preview reads only HEAD versus index. It must never represent the
// complete working tree or enter the full-list delta cache.
fn workspace_git_status_index_preview(repo: &Repository) -> HostResult<Value> {
    let mut options = StatusOptions::new();
    options
        .show(git2::StatusShow::Index)
        .include_untracked(false)
        .recurse_untracked_dirs(false)
        .include_ignored(false)
        .include_unmodified(false);
    collect_mobile_git_status(repo, &mut options, MAX_MOBILE_GIT_STATUS_ITEMS)
}

fn collect_mobile_git_status(
    repo: &Repository,
    options: &mut StatusOptions,
    limit: usize,
) -> HostResult<Value> {
    let statuses = repo
        .statuses(Some(options))
        .map_err(|error| HostError::state(format!("Git status failed: {error}")))?;
    let mut items = Vec::new();
    for entry in statuses.iter() {
        let Ok(path) = entry.path() else { continue };
        if is_protected_workspace_path(Path::new(path)) {
            continue;
        }
        let status = entry.status();
        if alera_core::git::is_ignored_junction(repo, path, status) {
            continue;
        }
        let label = if status.contains(Status::CONFLICTED) {
            "conflict"
        } else if status.intersects(Status::INDEX_DELETED | Status::WT_DELETED) {
            "deleted"
        } else if status.intersects(Status::INDEX_NEW | Status::WT_NEW) {
            "added"
        } else if status.intersects(Status::INDEX_RENAMED | Status::WT_RENAMED) {
            "renamed"
        } else {
            "modified"
        };
        let staged = status.intersects(
            Status::INDEX_NEW
                | Status::INDEX_MODIFIED
                | Status::INDEX_DELETED
                | Status::INDEX_RENAMED
                | Status::INDEX_TYPECHANGE,
        );
        let unstaged = status.intersects(
            Status::WT_NEW
                | Status::WT_MODIFIED
                | Status::WT_DELETED
                | Status::WT_RENAMED
                | Status::WT_TYPECHANGE
                | Status::CONFLICTED,
        );
        items.push(json!({
            "relativePath": path,
            "status": label,
            "staged": staged,
            "unstaged": unstaged,
            "untracked": status.contains(Status::WT_NEW),
        }));
        if items.len() > limit {
            break;
        }
    }
    let truncated = items.len() > limit;
    items.truncate(limit);
    Ok(json!({"items": items, "truncated": truncated}))
}

async fn update_mobile_workspace_git_stage(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    let stage = payload
        .get("stage")
        .and_then(Value::as_bool)
        .ok_or_else(|| HostError::format("Git staging action must be a boolean"))?;
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Workspace Git staging", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        mutate_mobile_git_stage(root.canonical_path(), &path, stage)
    })
    .await
}

async fn update_mobile_workspace_git_stage_batch(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != alera_core::runtime::WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let stage = payload.get("stage").and_then(Value::as_bool).ok_or_else(|| HostError::format("Missing staging action"))?;
    let raw = payload.get("relativePaths").and_then(Value::as_array).ok_or_else(|| HostError::format("Missing file selection"))?;
    if raw.is_empty() || raw.len() > MAX_MOBILE_GIT_STATUS_ITEMS {
        return Err(HostError::format("Select 1 to 200 visible changed files"));
    }
    let paths = raw.iter().map(|value| value.as_str().filter(|path| !path.is_empty() && path.len() <= 4096)
        .map(str::to_owned).ok_or_else(|| HostError::format("Invalid file selection")))
        .collect::<HostResult<Vec<_>>>()?;
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Batch Git staging", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        mutate_mobile_git_stage_batch(root.canonical_path(), &paths, stage)?;
        Ok(json!({"workspaceId":workspace.id,"relativePaths":paths,"staged":stage}))
    }).await
}

fn mutate_mobile_git_stage(root: &Path, relative_path: &str, stage: bool) -> HostResult<Value> {
    mutate_mobile_git_stage_batch(root, &[relative_path.to_owned()], stage)?;
    Ok(json!({"relativePath":relative_path,"staged":stage}))
}

fn mutate_mobile_git_stage_batch(root: &Path, paths: &[String], stage: bool) -> HostResult<()> {
    let repo = open_mobile_git_repository(root)?;
    let mut index = repo.index().map_err(|error| HostError::state(format!("Git index failed: {error}")))?;
    index.read(true).map_err(|_| HostError::state("Git index unavailable"))?;
    // Work in a single in-memory index and persist only after every file has
    // been validated. Compare the original index entries against a fresh read
    // before writing, to detect intervening external staging.
    let original = index.iter().map(|entry| (entry.path,entry.id,entry.mode,entry.flags,entry.flags_extended)).collect::<Vec<_>>();
    let observed_head = repo.head();
    let head = observed_head.as_ref().ok().map(|head| (head.name().ok().map(str::to_owned),head.target()));
    // Build the immutable HEAD index once, from the same observation that
    // the final HEAD/index guard checks. Stage never needs this baseline.
    let mut head_index = if stage || paths.is_empty() {
        None
    } else {
        mobile_git_head_index(observed_head)?
    };
    // Resolve the exact selected paths in one status pass before mutating the
    // in-memory index. The final fresh HEAD/index guard remains authoritative.
    let statuses = mobile_git_stage_statuses(&repo, paths)?;
    let changes = paths
        .iter()
        .zip(statuses)
        .map(|(relative_path, status)| {
            mobile_git_stage_change(root, &index, relative_path, stage, status)
        })
        .collect::<HostResult<Vec<_>>>()?;
    apply_mobile_git_changes(&mut index, &changes, head_index.as_mut(), stage)?;
    let fresh = open_mobile_git_repository(root)?;
    let mut current = fresh.index().map_err(|_| HostError::state("Git index unavailable"))?;
    current.read(true).map_err(|_| HostError::state("Git index unavailable"))?;
    let entries = current.iter().map(|entry| (entry.path,entry.id,entry.mode,entry.flags,entry.flags_extended)).collect::<Vec<_>>();
    if entries != original || fresh.head().ok().map(|head| (head.name().ok().map(str::to_owned),head.target())) != head {
        return Err(HostError::state("HEAD or index changed; refresh before staging"));
    }
    index.write().map_err(|error| HostError::state(format!("Git index write failed: {error}")))?;
    Ok(())
}

/// `None` before the first commit.
fn mobile_git_head_index<'repo>(
    head: Result<git2::Reference<'repo>, git2::Error>,
) -> HostResult<Option<HeadIndexEntries<'repo>>> {
    let error = |error: git2::Error| HostError::state(format!("Git HEAD index failed: {error}"));
    let tree = match head {
        Ok(head) => Some(head.peel_to_tree().map_err(error)?),
        Err(err) if err.code() == git2::ErrorCode::UnbornBranch => None,
        Err(err) => return Err(error(err)),
    };
    tree.map(|tree| HeadIndexEntries::new(tree, false))
        .transpose()
        .map_err(error)
}

fn apply_mobile_git_stage(root: &Path, repo: &Repository, index: &mut Index, relative_path: &str, stage: bool) -> HostResult<()> {
    let path = mobile_git_stage_path(relative_path)?;
    let status = repo.status_file(path)
        .map_err(|_| HostError::state("Git stage path is not a changed file."))?;
    let change = mobile_git_stage_change(root, index, relative_path, stage, status)?;
    let mut head_index = if stage {
        None
    } else {
        mobile_git_head_index(repo.head())?
    };
    apply_mobile_git_changes(index, &[change], head_index.as_mut(), stage)
}

fn apply_mobile_git_changes(
    index: &mut Index,
    changes: &[IndexChange],
    head_index: Option<&mut HeadIndexEntries<'_>>,
    stage: bool,
) -> HostResult<()> {
    let action = if stage { "stage" } else { "unstage" };
    apply_index_changes(index, changes, head_index)
        .map_err(|error| HostError::state(format!("Git {action} failed: {error}")))
}

fn mobile_git_stage_path(relative_path: &str) -> HostResult<&Path> {
    let path = Path::new(relative_path);
    if relative_path.contains('\0')
        || path.as_os_str().is_empty()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || is_protected_workspace_path(path)
    {
        return Err(HostError::state(
            "Git stage path must be one workspace-relative file.",
        ));
    }
    Ok(path)
}

fn mobile_git_stage_statuses(repo: &Repository, paths: &[String]) -> HostResult<Vec<Status>> {
    // Preserve the single-file path and avoid constructing a status list for
    // the common one-row operation.
    let not_changed = || HostError::state("Git stage path is not a changed file.");
    if paths.len() <= 1 {
        return paths.iter().map(|raw| {
            let path = mobile_git_stage_path(raw)?;
            repo.status_file(path).map_err(|_| not_changed())
        }).collect();
    }
    let mut requested = std::collections::HashSet::with_capacity(paths.len());
    let mut exact = Vec::with_capacity(paths.len());
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .include_unmodified(false)
        .disable_pathspec_match(true);
    for raw in paths {
        let path = mobile_git_stage_path(raw)?;
        // libgit2 pathspecs are repository-relative with forward slashes.
        let name = path.components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>().join("/");
        if !requested.insert(name.clone()) {
            return Err(HostError::format("Duplicate staged file selection"));
        }
        options.pathspec(name.as_str());
        exact.push(name);
    }
    let statuses = repo.statuses(Some(&mut options))
        .map_err(|error| HostError::state(format!("Git status failed: {error}")))?;
    let mut observed = std::collections::HashMap::with_capacity(exact.len());
    for entry in statuses.iter() {
        let Ok(path) = entry.path() else { continue };
        // A literal directory or prefix must never authorize its children.
        if requested.contains(path) && observed.insert(path.to_owned(), entry.status()).is_some() {
            return Err(not_changed());
        }
    }
    exact.iter().map(|path| observed.get(path.as_str()).copied().ok_or_else(not_changed)).collect()
}

/// The checks of one path. Nothing is changed until the whole selection passed.
fn mobile_git_stage_change(
    root: &Path,
    index: &Index,
    relative_path: &str,
    stage: bool,
    status: Status,
) -> HostResult<IndexChange> {
    let path = mobile_git_stage_path(relative_path)?;
    if status.contains(Status::CONFLICTED)
        || status.intersects(Status::INDEX_RENAMED | Status::WT_RENAMED)
    {
        return Err(HostError::state(
            "Conflicted or renamed paths need desktop Git review first.",
        ));
    }
    if stage {
        let has_worktree_changes = status.intersects(
            Status::WT_NEW | Status::WT_MODIFIED | Status::WT_DELETED | Status::WT_TYPECHANGE,
        );
        if !has_worktree_changes {
            return Err(HostError::state("There are no new file changes to stage."));
        }
        if status.contains(Status::WT_DELETED) {
            if index.get_path(path, 0).is_none() {
                return Err(HostError::state("Cannot stage a deleted untracked file."));
            }
            Ok(IndexChange::Remove(path.to_path_buf()))
        } else {
            // Use the same no-follow file verification as the file browser.
            // Do not let an untrusted mobile path add a symlink or directory.
            let handle =
                open_workspace_file_root(&root.to_string_lossy()).map_err(workspace_file_error)?;
            read_workspace_file_range_from_root(&handle, relative_path, 0, 1)
                .map_err(workspace_file_error)?;
            Ok(IndexChange::Add(path.to_path_buf()))
        }
    } else {
        if !status.intersects(
            Status::INDEX_NEW
                | Status::INDEX_MODIFIED
                | Status::INDEX_DELETED
                | Status::INDEX_TYPECHANGE,
        ) {
            return Err(HostError::state("There are no staged changes to unstage."));
        }
        Ok(IndexChange::RestoreHead(path.to_path_buf()))
    }
}

async fn mobile_reviewed_git_commit(
    store: &RuntimeStore, operation: MobileWorkspaceFileOperation, payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != alera_core::runtime::WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace before committing."));
    }
    let roots = known_workspace_paths(store).await?;
    let path = workspace.path.clone();
    let root = spawn_blocking_workspace("Commit workspace validation", move || {
        let root = open_validated_mobile_workspace_root(&path, roots)?;
        open_mobile_git_repository(root.canonical_path())?;
        Ok(root.canonical_path().to_path_buf())
    }).await?;
    let workspace_id = workspace.id;
    if operation == MobileWorkspaceFileOperation::WorkspaceGitCommitPreview {
        return spawn_blocking_workspace("Staged commit preview", move || {
            let preview = alera_core::git::staged_commit_snapshot(&root)
                .map_err(|error| HostError::state(error.to_string()))?;
            Ok(json!({"workspaceId": workspace_id, "branch":preview.branch,
                "headOid":preview.head_oid,"indexTreeOid":preview.index_tree_oid,
                "stagedFiles":preview.staged_files,"paths":preview.paths}))
        }).await;
    }
    let branch = require_string_key(payload, "expectedBranch")?;
    let head = require_string_key(payload, "expectedHeadOid")?;
    let index = require_string_key(payload, "expectedIndexTreeOid")?;
    if branch.is_empty() || branch.len() > 255 ||
        [&head,&index].iter().any(|id| id.len()!=40 || !id.bytes().all(|byte| byte.is_ascii_hexdigit())) {
        return Err(HostError::format("An exact reviewed branch, HEAD and index tree are required."));
    }
    if operation == MobileWorkspaceFileOperation::WorkspaceGitCommitPatch {
        let path = require_string_key(payload, "relativePath")?;
        return spawn_blocking_workspace("Reviewed staged file patch", move || {
            let mut result = workspace_reviewed_staged_patch(&root, &branch, &head, &index, &path)?;
            result["workspaceId"] = json!(workspace_id);
            Ok(result)
        }).await;
    }
    if operation == MobileWorkspaceFileOperation::WorkspaceGitCommitMessage {
        let settings = store.effective_ai_assist_settings().await
            .map_err(|_| HostError::state("AI Assist settings unavailable"))?;
        // Reuse Native's isolated Codex/Claude read-only runner. A retained
        // control stream keeps the generation alive until its bounded timeout.
        let (controller, keepalive) = tokio::io::duplex(1);
        let mut result = crate::ai_commit_commands::generate_reviewed_commit_message(
            settings, &root, &branch, &head, &index, controller,
        ).await.map_err(|error| HostError::state(error.to_string()))?;
        drop(keepalive);
        result["workspaceId"] = json!(workspace_id);
        return Ok(result);
    }
    let message = require_string_key(payload, "message")?;
    spawn_blocking_workspace("Reviewed Git commit", move || {
        let oid = alera_core::git::commit_reviewed_staged(&root, &branch, &head, &index, &message)
            .map_err(|error| HostError::state(error.to_string()))?;
        Ok(json!({"workspaceId":workspace_id,"branch":branch,"parentOid":head,
            "indexTreeOid":index,"commitOid":oid}))
    }).await
}

fn workspace_reviewed_staged_patch(
    root: &Path, branch: &str, head: &str, index: &str, relative_path: &str,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    if path.as_os_str().is_empty() || path.components().any(|part| !matches!(part, Component::Normal(_)))
        || is_protected_workspace_path(path) {
        return Err(HostError::state("Staged patch requires one workspace-relative file."));
    }
    let observed = alera_core::git::staged_commit_snapshot(root)
        .map_err(|error| HostError::state(error.to_string()))?;
    if observed.branch != branch || observed.head_oid != head || observed.index_tree_oid != index {
        return Err(HostError::state("Staged changes or HEAD changed. Refresh the review."));
    }
    let repo = open_mobile_git_repository(root)?;
    let base = repo.find_commit(Oid::from_str(head).map_err(|_| HostError::format("Invalid HEAD"))?)
        .and_then(|commit| commit.tree()).map_err(|_| HostError::state("Reviewed HEAD unavailable"))?;
    let target = repo.find_tree(Oid::from_str(index).map_err(|_| HostError::format("Invalid index tree"))?)
        .map_err(|_| HostError::state("Reviewed index tree unavailable"))?;
    let mut options = mobile_git_diff_options(relative_path, false);
    let diff = repo.diff_tree_to_tree(Some(&base), Some(&target), Some(&mut options))
        .map_err(|error| HostError::state(format!("Staged diff failed: {error}")))?;
    validate_mobile_full_context_deltas(&diff, path, true)?;
    if diff.deltas().len() == 0 {
        return Err(HostError::state("File has no changes in the reviewed staged tree."));
    }
    let (bytes, truncated) = mobile_workspace_git_patch_budget::print(&diff, MAX_MOBILE_GIT_DIFF_BYTES, |_| true)
        .map_err(|error| HostError::state(format!("Staged patch failed: {error}")))?;
    Ok(json!({"branch":branch,"headOid":head,"indexTreeOid":index,"relativePath":relative_path,
        "patch":String::from_utf8_lossy(&bytes),"truncated":truncated}))
}

const MAX_MOBILE_GIT_HISTORY_COMMITS: usize = 100;
const MAX_MOBILE_GIT_HISTORY_TOTAL: usize = 1000;
/// Agent worktrees can leave hundreds of branches in an ordinary repository.
/// The limit only keeps a response at a size that a phone can hold.
const MAX_MOBILE_GIT_BRANCH_REFS: usize = 4096;
const MAX_MOBILE_GIT_GRAPH_PARENTS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MobileGitBranchScope {
    Head,
    All,
    Local,
    Remote,
    Favorites,
}

impl MobileGitBranchScope {
    fn from_payload(payload: &Value) -> HostResult<Self> {
        match payload.get("branchScope") {
            None => Ok(Self::Head),
            Some(Value::String(value)) => match value.as_str() {
                "head" => Ok(Self::Head),
                "all" => Ok(Self::All),
                "local" => Ok(Self::Local),
                "remote" => Ok(Self::Remote),
                "favorites" => Ok(Self::Favorites),
                _ => Err(HostError::format("Unknown Git branch scope.")),
            },
            _ => Err(HostError::format("Git branch scope must be a string.")),
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::All => "all",
            Self::Local => "local",
            Self::Remote => "remote",
            Self::Favorites => "favorites",
        }
    }
}

/// A mobile cursor is a consistency check, not an authorization token.
/// Every page is reconstructed from the current registered repository refs.
/// Its digest binds the requested traversal and the exact already-read prefix.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct MobileGitHistoryCursor {
    offset: usize,
    fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MobileGitSelectedBranch {
    name: String,
    remote: bool,
}

/// A visible tag is bound to both its tag object and peeled commit. Renaming,
/// deleting or retargeting it invalidates subsequent history pages and diffs.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MobileGitSelectedTag {
    name: String,
    object_oid: String,
    commit_oid: String,
}

fn mobile_git_selected_tag(payload: &Value) -> HostResult<Option<MobileGitSelectedTag>> {
    let tag: Option<MobileGitSelectedTag> = payload.get("selectedTag")
        .map(|value| serde_json::from_value(value.clone()))
        .transpose().map_err(|_| HostError::format("Invalid selected Git tag"))?;
    if let Some(tag) = &tag {
        if tag.name.is_empty() || tag.name.len() > 255 || tag.name.starts_with('-') ||
            tag.name.trim() != tag.name ||
            !git2::Reference::is_valid_name(&format!("refs/tags/{}",tag.name)) ||
            [&tag.object_oid,&tag.commit_oid].iter().any(|id| id.len() != 40 ||
                !id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))) {
            return Err(HostError::format("Invalid selected Git tag"));
        }
    }
    Ok(tag)
}

fn resolve_mobile_git_tag(repo: &Repository, tag: &MobileGitSelectedTag) -> HostResult<Oid> {
    let reference = repo.find_reference(&format!("refs/tags/{}", tag.name))
        .map_err(|_| HostError::state("Selected tag changed; refresh tags"))?;
    let object = Oid::from_str(&tag.object_oid).map_err(|_| HostError::format("Invalid tag object"))?;
    let expected = Oid::from_str(&tag.commit_oid).map_err(|_| HostError::format("Invalid tag commit"))?;
    if reference.target() != Some(object) ||
        reference.peel_to_commit().map(|commit| commit.id()).ok() != Some(expected) {
        return Err(HostError::state("Selected tag changed; refresh tags"));
    }
    Ok(expected)
}

#[derive(Default, Clone)]
struct MobileGitHistoryPage {
    enabled: bool,
    cursor: Option<MobileGitHistoryCursor>,
    selected_branch: Option<MobileGitSelectedBranch>,
    saved_branch_ref: Option<String>,
    selected_tag: Option<MobileGitSelectedTag>,
    known_snapshot: Option<MobileGitHistorySnapshot>,
    delta_enabled: bool,
    workspace_identity: Option<String>,
}

/// An entire loaded prefix, including the final page, not a paging cursor.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MobileGitHistorySnapshot {
    count: usize,
    roots_fingerprint: String,
    fingerprint: String,
}

impl MobileGitHistorySnapshot {
    fn valid(&self) -> bool {
        (1..=MAX_MOBILE_GIT_HISTORY_TOTAL).contains(&self.count)
            && [&self.roots_fingerprint, &self.fingerprint].iter().all(|hash|
                hash.len() == 64 && hash.bytes().all(|byte|
                    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    }

    fn new(roots_fingerprint: String, prefix: &Sha256, count: usize, truncated: bool) -> Self {
        let mut digest = prefix.clone();
        digest.update(b"mobile-git-history-snapshot-v1");
        digest.update([u8::from(truncated)]);
        Self { count, roots_fingerprint, fingerprint: hex::encode(digest.finalize()) }
    }
}

impl MobileGitHistoryPage {
    fn from_payload(payload: &Value, scope: MobileGitBranchScope) -> HostResult<Self> {
        let enabled = match payload.get("paged") {
            None => false,
            Some(Value::Bool(value)) => *value,
            _ => return Err(HostError::format("paged must be a boolean.")),
        };
        if !enabled && (payload.get("cursor").is_some() || payload.get("selectedBranch").is_some())
        {
            return Err(HostError::format(
                "Git history pagination must be explicitly enabled.",
            ));
        }
        let cursor: Option<MobileGitHistoryCursor> = payload
            .get("cursor")
            .map(|value| serde_json::from_value(value.clone()))
            .transpose()
            .map_err(|_| HostError::format("Invalid Git history cursor."))?;
        if cursor.as_ref().is_some_and(|cursor| {
            cursor.offset == 0
                || cursor.offset >= MAX_MOBILE_GIT_HISTORY_TOTAL
                || cursor.fingerprint.len() != 64
                || !cursor
                    .fingerprint
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
        }) {
            return Err(HostError::format("Invalid Git history cursor."));
        }
        let selected_branch: Option<MobileGitSelectedBranch> = payload
            .get("selectedBranch")
            .map(|value| serde_json::from_value(value.clone()))
            .transpose()
            .map_err(|_| HostError::format("Invalid selected Git branch."))?;
        if selected_branch.as_ref().is_some_and(|branch| {
            scope != MobileGitBranchScope::All
                || branch.name.is_empty()
                || branch.name.len() > 1024
                || branch.name.chars().any(char::is_control)
        }) {
            return Err(HostError::format("Invalid selected Git branch."));
        }
        let selected_tag = mobile_git_selected_tag(payload)?;
        if selected_tag.is_some() && (!enabled || scope != MobileGitBranchScope::All || selected_branch.is_some()) {
            return Err(HostError::format("Tag history requires a paged, exclusive tag selection"));
        }
        let known_snapshot: Option<MobileGitHistorySnapshot> = payload.get("knownSnapshot")
            .map(|value| serde_json::from_value(value.clone()))
            .transpose().map_err(|_| HostError::format("Invalid Git history snapshot"))?;
        if known_snapshot.as_ref().is_some_and(|snapshot|
            !enabled || cursor.is_some() || !snapshot.valid()) {
            return Err(HostError::format("Invalid Git history snapshot"));
        }
        // Resolve only against the same bounded direct branch inventory used
        // for ordinary history. This is an exclusive initial/refresh
        // selection, never an arbitrary revparse or an alternative cursor.
        // A known snapshot is checked only AFTER resolving this name into
        // the exact current local/remote branch and ordinary scope identity.
        let saved_branch_ref = match payload.get("savedBranchRef") {
            None => None,
            Some(Value::String(name)) if enabled
                && scope == MobileGitBranchScope::All
                && cursor.is_none()
                && selected_branch.is_none() && selected_tag.is_none()
                && !name.is_empty() && name != "HEAD"
                && name.len() <= 1037
                && !name.chars().any(char::is_control) => Some(name.clone()),
            _ => return Err(HostError::format("Invalid saved Git branch selection")),
        };
        let delta_enabled = match payload.get("historyDeltaV1") {
            None | Some(Value::Bool(false)) => false,
            Some(Value::Bool(true)) if enabled => true,
            _ => return Err(HostError::format("Git history delta requires paging")),
        };
        Ok(Self {
            enabled,
            cursor,
            selected_branch,
            saved_branch_ref,
            selected_tag,
            known_snapshot,
            delta_enabled,
            workspace_identity: None,
        })
    }
}

struct MobileGitBranchRef {
    name: String,
    oid: Oid,
    remote: bool,
}

fn resolve_mobile_git_saved_branch(
    refs: &[MobileGitBranchRef],
    saved: &str,
) -> HostResult<MobileGitSelectedBranch> {
    let mut matches = refs.iter().filter(|reference| {
        reference.name == saved
            || saved.strip_prefix(if reference.remote { "refs/remotes/" } else { "refs/heads/" })
                == Some(reference.name.as_str())
    });
    let reference = matches.next()
        .filter(|_| matches.next().is_none())
        .ok_or_else(|| HostError::state("Saved Git branch is missing or ambiguous. Refresh branch selection."))?;
    Ok(MobileGitSelectedBranch {
        name: reference.name.clone(),
        remote: reference.remote,
    })
}

/// Enumerate only direct local/remote-tracking branches of this exact repo.
/// Never resolve a mobile-provided ref, tag, reflog entry or arbitrary object.
/// Fail rather than silently discard part of a very wide reference inventory.
fn mobile_git_branch_refs(repo: &Repository) -> HostResult<Vec<MobileGitBranchRef>> {
    let mut peels = mobile_workspace_git_ref_scan::CommitPeels::default();
    mobile_git_branch_refs_with_peels(repo, &mut peels)
}

fn mobile_git_branch_refs_with_peels(
    repo: &Repository,
    peels: &mut mobile_workspace_git_ref_scan::CommitPeels,
) -> HostResult<Vec<MobileGitBranchRef>> {
    // One libgit2 iterator covers both branch namespaces. Two separate
    // iterators repeat the reference inventory scan before filtering.
    mobile_git_branch_refs_with_filters(repo, peels, &[None])
}

fn mobile_git_branch_refs_with_filters(
    repo: &Repository,
    peels: &mut mobile_workspace_git_ref_scan::CommitPeels,
    filters: &[Option<git2::BranchType>],
) -> HostResult<Vec<MobileGitBranchRef>> {
    let mut refs = Vec::new();
    for &filter in filters {
        let branches = repo
            .branches(filter)
            .map_err(|error| HostError::state(format!("Git branches failed: {error}")))?;
        for item in branches {
            let (branch, kind) =
                item.map_err(|error| HostError::state(format!("Git branches failed: {error}")))?;
            let reference = branch.get();
            // origin/HEAD is usually a symbolic alias, not another branch.
            if reference.symbolic_target_bytes().is_some() {
                continue;
            }
            let name = branch
                .name()
                .map_err(|error| HostError::state(format!("Git branch name failed: {error}")))?
                .ok_or_else(|| HostError::state("Git branch name is not Unicode."))?;
            if name.len() > 1024 {
                return Err(HostError::state(
                    "Git branch name is too long for mobile history.",
                ));
            }
            let oid = peels
                .peel(reference)
                .map_err(|error| HostError::state(format!("Git branch tip failed: {error}")))?;
            refs.push(MobileGitBranchRef {
                name: name.to_owned(),
                oid,
                remote: kind == git2::BranchType::Remote,
            });
            if refs.len() > MAX_MOBILE_GIT_BRANCH_REFS {
                return Err(HostError::state(format!(
                    "This repository has more than {MAX_MOBILE_GIT_BRANCH_REFS} branches. Use HEAD to see its history."
                )));
            }
        }
    }
    refs.sort_by(|a, b| (a.remote, &a.name).cmp(&(b.remote, &b.name)));
    Ok(refs)
}

fn mobile_git_include_branches(payload: &Value) -> HostResult<bool> {
    match payload.get("includeBranches") {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        _ => Err(HostError::format("includeBranches must be a boolean.")),
    }
}

async fn read_mobile_workspace_git_history(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let limit = payload
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(40);
    if limit == 0 || limit > MAX_MOBILE_GIT_HISTORY_COMMITS {
        return Err(HostError::format(
            "Git history limit must be between 1 and 100",
        ));
    }
    let scope = MobileGitBranchScope::from_payload(payload)?;
    let mut page = MobileGitHistoryPage::from_payload(payload, scope)?;
    page.workspace_identity = Some(json!([workspace.id,workspace.project_id,workspace.instance_id]).to_string());
    let favorites: Vec<String> = if scope == MobileGitBranchScope::Favorites {
        runtime_store
            .git_favorite_branches_for_workspace(&workspace.path)
            .await
            .map_err(|_| {
                HostError::state("Shared favorites are unavailable for this registered workspace.")
            })?
    } else if mobile_workspace_git_history_identity::needs_optional_favorites(scope, &page) {
        // Favorites are optional decorations outside the strict Favorites view.
        runtime_store
            .git_favorite_branches_for_workspace(&workspace.path)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace Git history", move || {
        let root = open_mobile_git_read_root(&workspace.path, roots)?;
        let repo=open_mobile_git_repository(root.canonical_path())?;
        let mut result=workspace_git_history_page_in_repository(&repo, root.canonical_path(), limit, scope, &favorites, &page)?;
        result["detachedHead"]=json!(repo.head_detached().unwrap_or(false));
        result["checkoutSupported"]=json!(true);
        Ok(result)
    })
    .await
}

#[cfg(test)]
fn workspace_git_history(root: &Path, limit: usize) -> HostResult<Value> {
    workspace_git_history_scoped(root, limit, MobileGitBranchScope::Head, &[])
}

#[cfg(test)]
fn workspace_git_history_scoped(
    root: &Path,
    limit: usize,
    scope: MobileGitBranchScope,
    favorites: &[String],
) -> HostResult<Value> {
    workspace_git_history_page(
        root,
        limit,
        scope,
        favorites,
        &MobileGitHistoryPage::default(),
    )
}

#[cfg(test)]
fn workspace_git_history_page(
    root: &Path,
    limit: usize,
    scope: MobileGitBranchScope,
    favorites: &[String],
    page: &MobileGitHistoryPage,
) -> HostResult<Value> {
    let repo = open_mobile_git_repository(root)?;
    workspace_git_history_page_in_repository(&repo, root, limit, scope, favorites, page)
}

fn workspace_git_history_page_in_repository(
    repo: &Repository,
    root: &Path,
    limit: usize,
    scope: MobileGitBranchScope,
    favorites: &[String],
    page: &MobileGitHistoryPage,
) -> HostResult<Value> {
    let favorites: std::collections::HashSet<&str> = favorites.iter().map(String::as_str).collect();
    let reference = repo
        .head()
        .map_err(|_| HostError::state("Workspace has no Git commits."))?;
    let branch = reference.shorthand().unwrap_or("HEAD").to_string();
    let mut peels = mobile_workspace_git_ref_scan::CommitPeels::default();
    let tag_tip = page.selected_tag.as_ref().map(|tag| resolve_mobile_git_tag(repo, tag)).transpose()?;
    let refs = if scope == MobileGitBranchScope::Head || tag_tip.is_some() {
        Vec::new()
    } else {
        mobile_git_branch_refs_with_peels(repo, &mut peels)?
    };
    // Normalize the saved name into the ordinary exact branch selection
    // before constructing the cursor/snapshot identity. Subsequent pages,
    // refresh and comparison use the same selectedBranch as legacy clients.
    let resolved_page;
    let page = if let Some(saved) = &page.saved_branch_ref {
        let mut resolved = page.clone();
        resolved.selected_branch = Some(resolve_mobile_git_saved_branch(&refs, saved)?);
        resolved.saved_branch_ref = None;
        resolved_page = resolved;
        &resolved_page
    } else {
        page
    };
    let selected = refs
        .iter()
        .filter(|reference| match scope {
            MobileGitBranchScope::Head => false,
            MobileGitBranchScope::All => true,
            MobileGitBranchScope::Local => !reference.remote,
            MobileGitBranchScope::Remote => reference.remote,
            // Classic stores branch shorthand names. A matching local and remote
            // shorthand is not silently resolved into a different arbitrary ref.
            MobileGitBranchScope::Favorites => {
                !reference.remote && favorites.contains(reference.name.as_str())
            }
        })
        .filter(|reference| {
            page.selected_branch.as_ref().is_none_or(|branch| {
                branch.name == reference.name && branch.remote == reference.remote
            })
        })
        .collect::<Vec<_>>();
    if page.selected_branch.is_some() && selected.len() != 1 {
        return Err(HostError::state(
            "Selected Git branch no longer exists. Refresh branch selection.",
        ));
    }
    let include_head = page.selected_branch.is_none() && tag_tip.is_none()
        && matches!(
            scope,
            MobileGitBranchScope::Head | MobileGitBranchScope::All
        );
    let head_oid = if include_head {
        Some(peels.peel(&reference)
            .map_err(|error| HostError::state(format!("Git HEAD failed: {error}")))?)
    } else {
        None
    };
    let mut response = json!({"branch":branch, "branchScope":scope.as_str(),
        "commits":[], "truncated":false});
    let mut fingerprint = mobile_workspace_git_history_identity::populate(
        &mut response, root, scope, head_oid, &selected, &favorites, page)?;
    if selected.is_empty() && !include_head && tag_tip.is_none() {
        if page.cursor.is_some() {
            return Err(HostError::state(
                "Git history changed. Refresh before loading more.",
            ));
        }
        return Ok(response);
    }
    let offset = page.cursor.as_ref().map_or(0, |cursor| cursor.offset);
    let limit = if page.enabled {
        limit.min(MAX_MOBILE_GIT_HISTORY_TOTAL - offset)
    } else {
        limit
    };
    let roots_digest = fingerprint.clone().finalize();
    let roots_fingerprint = hex::encode(roots_digest);
    let snapshot_eligible = page.enabled && mobile_workspace_git_history_cache::eligible(repo);
    // Stable scope excludes moving tips but includes the exact registered
    // workspace instance and selected branch/tag. An old proof never grants
    // access to objects; all reused IDs must be in the fresh traversal.
    let delta_scope = (snapshot_eligible && page.delta_enabled).then(|| json!({
        "root": root, "workspace": page.workspace_identity, "scope": scope.as_str(),
        "branch": page.selected_branch.as_ref().map(|branch| json!({"name":branch.name,"remote":branch.remote})),
        "tag": page.selected_tag,
    }).to_string());
    let known = page.known_snapshot.as_ref().filter(|snapshot|
        snapshot_eligible && snapshot.roots_fingerprint == roots_fingerprint);
    let previous = delta_scope.as_ref().zip(page.known_snapshot.as_ref())
        .filter(|(_, proof)| proof.roots_fingerprint != roots_fingerprint)
        .and_then(|(key, proof)| mobile_workspace_git_history_delta::get(key, proof));
    let target = previous.as_ref().map_or(0, |ids|
        (ids.len() + limit).min(MAX_MOBILE_GIT_HISTORY_TOTAL) + 1);
    let required = (offset + limit + 1).max(known.map_or(0, |snapshot| snapshot.count + 1)).max(target);
    let cache_key = snapshot_eligible.then(|| roots_digest.into());
    let make_walk = || mobile_workspace_git_history_cache::build_walk(
        repo, head_oid, selected.iter().map(|reference| reference.oid), tag_tip);
    // Only a single branch/HEAD root admits a linear proof. The cache
    // eligibility check excludes shallow/grafted/replacement histories.
    let single_root = if snapshot_eligible && tag_tip.is_none() {
        match (head_oid, selected.as_slice()) {
            (Some(id), []) => Some(id),
            (None, [reference]) => Some(reference.oid),
            _ => None,
        }
    } else { None };
    let ids = match (cache_key, single_root) {
        // Prove current history from Git, then reuse the fresh traversal for
        // later pages. Never use an old cached prefix as a fresh receipt.
        (Some(key), Some(tip)) if known.is_some() || previous.is_some() =>
            mobile_workspace_git_history_cache::revalidate_single_root_history_ids(key, required, repo, tip)?,
        (Some(key), None) if known.is_some() || previous.is_some() =>
            mobile_workspace_git_history_cache::revalidate_history_ids(key, required, make_walk)?,
        (Some(key), Some(tip)) if offset == 0 =>
            mobile_workspace_git_history_cache::single_root_first_page_ids(key, required, repo, tip)?,
        _ => mobile_workspace_git_history_cache::history_ids(cache_key, required, offset > 0, make_walk)?,
    };
    if let Some(known) = known {
        if ids.len() >= known.count {
            let mut prefix = fingerprint.clone();
            for id in &ids[..known.count] {
                prefix.update(id.as_bytes());
            }
            let truncated = ids.len() > known.count;
            let current = MobileGitHistorySnapshot::new(roots_fingerprint.clone(), &prefix, known.count, truncated);
            if &current == known {
                if let Some(key) = &delta_scope {
                    mobile_workspace_git_history_delta::remember(key, &current, &ids[..known.count]);
                }
                response["snapshot"] = json!(current);
                response["unchanged"] = json!(true);
                response["truncated"] = json!(truncated);
                if truncated && known.count < MAX_MOBILE_GIT_HISTORY_TOTAL {
                    response["nextCursor"] = json!({"offset":known.count,
                        "fingerprint":hex::encode(prefix.finalize())});
                }
                return Ok(response);
            }
        }
    }
    if let Some((old, base)) = previous.as_ref().zip(page.known_snapshot.as_ref()) {
        if let Some((count, edits)) = mobile_workspace_git_history_delta::plan(old, &ids, limit) {
            let truncated = ids.len() > count;
            let mut prefix = fingerprint.clone();
            for id in &ids[..count] { prefix.update(id.as_bytes()); }
            let proof = MobileGitHistorySnapshot::new(roots_fingerprint.clone(), &prefix, count, truncated);
            let mut rows = Vec::with_capacity(edits.len());
            for edit in edits {
                rows.push(match edit {
                    mobile_workspace_git_history_delta::Edit::Reuse(start, len) => json!([start,len]),
                    mobile_workspace_git_history_delta::Edit::New(id) => mobile_git_history_commit(repo, id, true)?,
                });
            }
            let order = mobile_workspace_git_history_delta::order_fingerprint(&proof, truncated, &ids[..count]);
            response["historyDelta"] = json!({"base":base,"rows":rows,"orderFingerprint":order});
            response["snapshot"] = json!(proof);
            response["truncated"] = json!(truncated);
            if truncated && count < MAX_MOBILE_GIT_HISTORY_TOTAL {
                response["nextCursor"] = json!({"offset":count,"fingerprint":hex::encode(prefix.finalize())});
            }
            if let Some(key) = &delta_scope {
                mobile_workspace_git_history_delta::remember(key, &proof, &ids[..count]);
            }
            return Ok(response);
        }
    }
    if ids.len() < offset {
        return Err(HostError::state("Git history changed. Refresh before loading more."));
    }
    for id in &ids[..offset] {
        fingerprint.update(id.as_bytes());
    }
    if let Some(cursor) = &page.cursor {
        if hex::encode(fingerprint.clone().finalize()) != cursor.fingerprint {
            return Err(HostError::state(
                "Git history changed. Refresh before loading more.",
            ));
        }
    }
    let mut commits = Vec::new();
    let truncated = ids.len() > offset + limit;
    for &id in ids.iter().skip(offset).take(limit) {
        if page.enabled {
            fingerprint.update(id.as_bytes());
        }
        commits.push(mobile_git_history_commit(repo, id, page.enabled || scope != MobileGitBranchScope::Head)?);
    }
    let loaded = offset + commits.len();
    response["commits"] = Value::Array(commits);
    response["truncated"] = json!(truncated);
    if snapshot_eligible && loaded > 0 {
        let proof = MobileGitHistorySnapshot::new(roots_fingerprint, &fingerprint, loaded, truncated);
        if let Some(key) = &delta_scope {
            mobile_workspace_git_history_delta::remember(key, &proof, &ids[..loaded]);
        }
        response["snapshot"] = json!(proof);
    }
    if page.enabled && truncated && loaded < MAX_MOBILE_GIT_HISTORY_TOTAL {
        response["nextCursor"] =
            json!({"offset":loaded, "fingerprint":hex::encode(fingerprint.finalize())});
    }
    Ok(response)
}

fn mobile_git_history_commit(repo: &Repository, id: Oid, graph: bool) -> HostResult<Value> {
    let commit = repo.find_commit(id)
        .map_err(|error| HostError::state(format!("Git history failed: {error}")))?;
    if graph && commit.parent_count() > MAX_MOBILE_GIT_GRAPH_PARENTS {
        return Err(HostError::state("Git merge exceeds the mobile 64-parent topology limit."));
    }
    Ok(json!({
        "id": id.to_string(),
        "summary": commit.summary().ok().flatten().unwrap_or("").chars().take(240).collect::<String>(),
        "message": commit.message().unwrap_or("").chars().take(8192).collect::<String>(),
        "author": commit.author().name().unwrap_or("").chars().take(180).collect::<String>(),
        "timestamp": commit.time().seconds(),
        "parents": commit.parent_ids().map(|parent| parent.to_string()).take(if graph {MAX_MOBILE_GIT_GRAPH_PARENTS} else {8}).collect::<Vec<_>>(),
    }))
}

const MAX_MOBILE_GIT_COMPARE_ITEMS: usize = 200;

async fn read_mobile_workspace_git_comparison(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let target_commit = require_string_key(payload, "targetCommit")?;
    let base_commit = optional_string_key(payload, "baseCommit");
    let include_branches = mobile_git_include_branches(payload)?;
    let selected_tag = mobile_git_selected_tag(payload)?;
    let roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace Git commit comparison", move || {
        let root = open_mobile_git_read_root(&workspace.path, roots)?;
        workspace_git_compare_with_tag(
            root.canonical_path(), base_commit.as_deref(), &target_commit,
            include_branches, selected_tag.as_ref(),
        )
    })
    .await
}

async fn read_mobile_workspace_git_revision_patch(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let target_commit = require_string_key(payload, "targetCommit")?;
    let base_commit = optional_string_key(payload, "baseCommit");
    let relative_path = require_string_key(payload, "relativePath")?;
    let full_context = mobile_git_full_context(payload)?;
    let include_branches = mobile_git_include_branches(payload)?;
    let selected_tag = mobile_git_selected_tag(payload)?;
    let roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace Git revision patch", move || {
        let root = open_mobile_git_read_root(&workspace.path, roots)?;
        workspace_git_revision_patch_with_tag(
            root.canonical_path(), base_commit.as_deref(), &target_commit,
            &relative_path, full_context, include_branches, selected_tag.as_ref(),
        )
    })
    .await
}

fn open_mobile_git_repository(root: &Path) -> HostResult<Repository> {
    let repo = Repository::open(root)
        .map_err(|_| HostError::state("Workspace is not a Git repository."))?;
    let actual_root = repo
        .workdir()
        .and_then(|directory| dunce::canonicalize(directory).ok())
        .ok_or_else(|| HostError::state("Workspace Git worktree is unavailable."))?;
    if actual_root != root {
        return Err(HostError::state(
            "Git root does not match the selected workspace.",
        ));
    }
    Ok(repo)
}

/// Never resolve a mobile-supplied branch name, tag or arbitrary Git object.
/// Only HEAD or explicitly opted-in registered repository branch tips can
/// authorize a complete commit SHA.
fn checked_mobile_git_commit<'repo>(
    repo: &'repo Repository,
    raw_sha: &str,
    branch_tips: &[Oid],
) -> HostResult<git2::Commit<'repo>> {
    if raw_sha.len() != 40 || !raw_sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(HostError::format(
            "A full 40-character Git commit SHA is required.",
        ));
    }
    let oid =
        Oid::from_str(raw_sha).map_err(|_| HostError::format("Git commit SHA is invalid."))?;
    let head = repo
        .head()
        .and_then(|reference| reference.peel_to_commit())
        .map_err(|_| HostError::state("Workspace has no Git HEAD commit."))?;
    let in_head = head.id() == oid || repo.graph_descendant_of(head.id(), oid).unwrap_or(false);
    if !in_head && !mobile_workspace_git_commit_access::reachable_from_any(repo, branch_tips, oid) {
        return Err(HostError::state(
            "Commit is not reachable from the selected workspace HEAD or authorized branch tips.",
        ));
    }
    repo.find_commit(oid)
        .map_err(|_| HostError::state("Commit is unavailable in the selected workspace."))
}

#[cfg(test)]
fn workspace_git_revision_patch(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
    relative_path: &str,
) -> HostResult<Value> {
    workspace_git_revision_patch_with_context(
        root,
        base_commit,
        target_commit,
        relative_path,
        false,
    )
}

#[cfg(test)]
fn workspace_git_revision_patch_with_context(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
    relative_path: &str,
    full_context: bool,
) -> HostResult<Value> {
    workspace_git_revision_patch_scoped(
        root,
        base_commit,
        target_commit,
        relative_path,
        full_context,
        false,
    )
}

#[cfg(test)]
fn workspace_git_revision_patch_scoped(
    root: &Path, base_commit: Option<&str>, target_commit: &str, relative_path: &str,
    full_context: bool, include_branches: bool,
) -> HostResult<Value> {
    workspace_git_revision_patch_with_tag(root, base_commit, target_commit, relative_path,
        full_context, include_branches, None)
}

fn workspace_git_revision_patch_with_tag(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
    relative_path: &str,
    full_context: bool,
    include_branches: bool,
    selected_tag: Option<&MobileGitSelectedTag>,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || is_protected_workspace_path(path)
    {
        return Err(HostError::state("Git revision patch path is invalid."));
    }
    let repo = open_mobile_git_repository(root)?;
    let mut branch_tips = mobile_git_authorized_branch_tips(&repo, include_branches)?;
    if let Some(tag) = selected_tag { branch_tips.push(resolve_mobile_git_tag(&repo, tag)?); }
    let target = checked_mobile_git_commit(&repo, target_commit, &branch_tips)?;
    let base = base_commit
        .map(|sha| checked_mobile_git_commit(&repo, sha, &branch_tips))
        .transpose()?;
    workspace_git_revision_patch_for_commits(&repo, base, target, base_commit, relative_path,
        full_context, include_branches, selected_tag)
}

fn workspace_git_revision_patch_for_commits(
    repo: &Repository, base: Option<git2::Commit<'_>>, target: git2::Commit<'_>,
    base_commit: Option<&str>, relative_path: &str, full_context: bool,
    include_branches: bool, selected_tag: Option<&MobileGitSelectedTag>,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    let base_tree = base
        .as_ref()
        .map(|commit| commit.tree())
        .transpose()
        .map_err(|error| HostError::state(format!("Git revision patch failed: {error}")))?;
    let target_tree = target
        .tree()
        .map_err(|error| HostError::state(format!("Git revision patch failed: {error}")))?;
    let mut options = mobile_git_diff_options(relative_path, full_context);
    let diff = repo
        .diff_tree_to_tree(base_tree.as_ref(), Some(&target_tree), Some(&mut options))
        .map_err(|error| HostError::state(format!("Git revision patch failed: {error}")))?;
    validate_mobile_full_context_deltas(&diff, path, full_context)?;
    if !diff
        .deltas()
        .any(|delta| delta.old_file().path() == Some(path) || delta.new_file().path() == Some(path))
    {
        return Err(HostError::state(
            "File has no changes between selected commits.",
        ));
    }
    let (patch, truncated) = mobile_workspace_git_patch_budget::print(&diff, MAX_MOBILE_GIT_DIFF_BYTES, |delta| {
        delta.old_file().path() == Some(path) || delta.new_file().path() == Some(path)
    })
    .map_err(|error| HostError::state(format!("Git revision patch failed: {error}")))?;
    Ok(json!({
        "baseCommit": base_commit,
        "targetCommit": target.id().to_string(),
        "relativePath": relative_path,
        "patch": String::from_utf8_lossy(&patch),
        "truncated": truncated,
        "fullContext": full_context,
        "includeBranches": include_branches,
        "selectedTag": selected_tag,
    }))
}

fn mobile_git_authorized_branch_tips(
    repo: &Repository,
    include_branches: bool,
) -> HostResult<Vec<Oid>> {
    if !include_branches {
        return Ok(Vec::new());
    }
    let mut tips = mobile_git_branch_refs(repo)?
        .into_iter()
        .map(|reference| reference.oid)
        .collect::<Vec<_>>();
    tips.sort_unstable();
    tips.dedup();
    Ok(tips)
}

#[cfg(test)]
fn workspace_git_compare(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
) -> HostResult<Value> {
    workspace_git_compare_scoped(root, base_commit, target_commit, false)
}

#[cfg(test)]
fn workspace_git_compare_scoped(
    root: &Path, base_commit: Option<&str>, target_commit: &str, include_branches: bool,
) -> HostResult<Value> {
    workspace_git_compare_with_tag(root, base_commit, target_commit, include_branches, None)
}
fn workspace_git_compare_with_tag(
    root: &Path, base_commit: Option<&str>, target_commit: &str,
    include_branches: bool, selected_tag: Option<&MobileGitSelectedTag>,
) -> HostResult<Value> {
    let repo = open_mobile_git_repository(root)?;
    let mut branch_tips = mobile_git_authorized_branch_tips(&repo, include_branches)?;
    if let Some(tag) = selected_tag { branch_tips.push(resolve_mobile_git_tag(&repo, tag)?); }
    let target = checked_mobile_git_commit(&repo, target_commit, &branch_tips)?;
    let base = base_commit
        .map(|sha| checked_mobile_git_commit(&repo, sha, &branch_tips))
        .transpose()?;
    workspace_git_compare_for_commits(&repo, base, target, base_commit, include_branches, selected_tag)
}

fn workspace_git_compare_for_commits(
    repo: &Repository, base: Option<git2::Commit<'_>>, target: git2::Commit<'_>,
    base_commit: Option<&str>, include_branches: bool, selected_tag: Option<&MobileGitSelectedTag>,
) -> HostResult<Value> {
    let base_tree = base
        .as_ref()
        .map(|commit| commit.tree())
        .transpose()
        .map_err(|error| HostError::state(format!("Git comparison failed: {error}")))?;
    let target_tree = target
        .tree()
        .map_err(|error| HostError::state(format!("Git comparison failed: {error}")))?;
    let diff = repo
        .diff_tree_to_tree(base_tree.as_ref(), Some(&target_tree), None)
        .map_err(|error| HostError::state(format!("Git comparison failed: {error}")))?;
    let mut items = Vec::new();
    for delta in diff.deltas() {
        let old_path = delta.old_file().path().and_then(Path::to_str);
        let new_path = delta.new_file().path().and_then(Path::to_str);
        let Some(relative_path) = new_path.or(old_path) else {
            continue;
        };
        if is_protected_workspace_path(Path::new(relative_path)) {
            continue;
        }
        let status = match delta.status() {
            Delta::Added => "added",
            Delta::Deleted => "deleted",
            Delta::Renamed => "renamed",
            Delta::Copied => "copied",
            Delta::Typechange => "typechange",
            _ => "modified",
        };
        items.push(json!({
            "relativePath": relative_path,
            "oldPath": old_path,
            "newPath": new_path,
            "status": status,
        }));
        if items.len() > MAX_MOBILE_GIT_COMPARE_ITEMS {
            break;
        }
    }
    let truncated = items.len() > MAX_MOBILE_GIT_COMPARE_ITEMS;
    items.truncate(MAX_MOBILE_GIT_COMPARE_ITEMS);
    Ok(json!({
        "baseCommit": base_commit,
        "targetCommit": target.id().to_string(),
        "items": items,
        "truncated": truncated,
        "includeBranches": include_branches,
        "selectedTag": selected_tag,
    }))
}

async fn read_mobile_prompt_attachment(runtime_dir: PathBuf, payload: &Value) -> HostResult<Value> {
    let requested_path = require_string_key(payload, "path")?;
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let length = payload
        .get("length")
        .and_then(Value::as_u64)
        .unwrap_or(alera_core::workspace_files::MAX_REMOTE_READ_BYTES);
    spawn_blocking_workspace("Prompt attachment read", move || {
        let canonical_path = dunce::canonicalize(&requested_path)
            .map_err(|_| HostError::state("Prompt attachment is unavailable."))?;
        let root = prompt_attachment_root(&runtime_dir, &canonical_path)?;
        let root =
            open_workspace_file_root(&root.to_string_lossy()).map_err(workspace_file_error)?;
        let relative_path = canonical_path
            .strip_prefix(root.canonical_path())
            .ok()
            .and_then(|path| path.to_str())
            .filter(|path| !path.is_empty())
            .ok_or_else(|| HostError::state("Prompt attachment path is invalid."))?
            .to_string();
        let range = read_workspace_file_range_from_root(&root, &relative_path, offset, length)
            .map_err(workspace_file_error)?;
        Ok(workspace_range_response(relative_path, range))
    })
    .await
}

fn workspace_range_response(
    relative_path: String,
    range: alera_core::workspace_files::WorkspaceFileRange,
) -> Value {
    json!({
        "relativePath": relative_path,
        "offset": range.offset,
        "nextOffset": range.next_offset,
        "totalBytes": range.total_bytes,
        "mimeType": range.mime_type,
        "isText": range.is_text,
        "dataBase64": STANDARD.encode(range.bytes),
    })
}

async fn workspace_for_mobile_file_request(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Workspace> {
    let workspace_id = require_string_key(payload, "workspaceId")?;
    runtime_store
        .find_workspace(&workspace_id)
        .await
        .map_err(|error| HostError::state(error.to_string()))?
        .ok_or_else(|| HostError::state(format!("Workspace not found: {workspace_id}")))
}

async fn workspace_for_mobile_git_read(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<GitReadWorkspace> {
    let workspace_id = require_string_key(payload, "workspaceId")?;
    runtime_store
        .find_git_read_workspace(&workspace_id)
        .await
        .map_err(|error| HostError::state(error.to_string()))?
        .ok_or_else(|| HostError::state(format!("Workspace not found: {workspace_id}")))
}

async fn mobile_workspace_file_root(
    runtime_store: &RuntimeStore,
    payload: &Value,
    workspace: &Workspace,
) -> HostResult<String> {
    let candidate = optional_string_key(payload, "cwd").unwrap_or_else(|| workspace.path.clone());
    let roots = known_workspace_paths(runtime_store).await?;
    let display_candidate = candidate.clone();
    spawn_blocking_workspace("Workspace root validation", move || {
        let candidate_root = dunce::canonicalize(&candidate).map_err(|error| {
            HostError::state(format!("Codex working directory is unavailable: {error}"))
        })?;
        let roots = roots
            .iter()
            .filter_map(|path| dunce::canonicalize(path).ok())
            .collect();
        if !candidate_root.is_dir() {
            return Err(HostError::state(format!(
                "Codex working directory is not a directory: {}",
                candidate_root.display()
            )));
        }
        validated_mobile_workspace_root(&candidate_root, roots).map_err(|error| {
            HostError::state(format!(
                "Codex working directory is unavailable: {} ({error})",
                Path::new(&display_candidate).display()
            ))
        })
    })
    .await
}

async fn known_workspace_paths(runtime_store: &RuntimeStore) -> HostResult<Vec<String>> {
    Ok(runtime_store
        .list_all_workspaces()
        .await
        .map_err(|error| HostError::state(error.to_string()))?
        .into_iter()
        .map(|workspace| workspace.path)
        .collect())
}

// Only for a read confined to the exact registered workspace root. Nested
// repositories, cross-workspace operations and writes need the full registry.
async fn known_mobile_git_read_roots(
    runtime_store: &RuntimeStore,
    candidate: &str,
) -> HostResult<Vec<String>> {
    runtime_store
        .git_status_root_candidates(candidate)
        .await
        .map_err(|error| HostError::state(error.to_string()))
}

/// Resolve a regular file under the same pinned workspace boundary as Explorer properties.
pub(super) async fn validate_mobile_desktop_file(
    store: &RuntimeStore, workspace_id: &str, relative_path: &str, include_hidden: bool,
) -> HostResult<Workspace> {
    let workspace = workspace_for_mobile_file_request(store, &json!({"workspaceId":workspace_id})).await?;
    if workspace.status != alera_core::runtime::WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let roots = known_workspace_paths(store).await?;
    let path = relative_path.to_owned();
    let root_path = workspace.path.clone();
    spawn_blocking_workspace("Desktop navigation file validation", move || {
        let root = open_validated_mobile_workspace_root(&root_path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&root, &roots, &path, "")?;
        alera_core::workspace_files::inspect_workspace_entry_details(&root, &path, false, include_hidden, false)
            .map_err(workspace_file_error)?;
        Ok(())
    }).await?;
    Ok(workspace)
}

async fn spawn_blocking_workspace<T: Send + 'static>(
    operation: &'static str,
    task: impl FnOnce() -> HostResult<T> + Send + 'static,
) -> HostResult<T> {
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|error| HostError::state(format!("{operation} failed: {error}")))?
}

fn absolute_workspace_file_target(
    requested: &str,
    roots: Vec<String>,
) -> HostResult<(WorkspaceFileRoot, String)> {
    let candidate = dunce::canonicalize(requested)
        .map_err(|_| HostError::state("Workspace file is unavailable."))?;
    let root = roots
        .into_iter()
        .filter_map(|root| open_workspace_file_root(&root).ok())
        .filter(|root| candidate.starts_with(root.canonical_path()))
        .max_by_key(|root| root.canonical_path().components().count())
        .ok_or_else(|| HostError::state("Workspace file is outside known workspaces."))?;
    let relative = candidate
        .strip_prefix(root.canonical_path())
        .ok()
        .and_then(|path| path.to_str())
        .filter(|path| !path.is_empty())
        .ok_or_else(|| HostError::state("Workspace file path is invalid."))?;
    let relative = relative.to_string();
    #[cfg(windows)]
    let relative = relative.replace('\\', "/");
    Ok((root, relative))
}

// The exact registered root is already the deepest possible authorization
// boundary. Opening it verifies its directory handle against the canonical
// path; no unrelated registered directory can make that boundary narrower.
// Keep the original containment/protected-path validation for aliases or
// descendants, and do not cache directory handles or authorization.
fn open_mobile_git_read_root(
    candidate: &str,
    roots: Vec<String>,
) -> HostResult<WorkspaceFileRoot> {
    if roots.iter().any(|root| root == candidate) {
        return open_workspace_file_root(candidate).map_err(workspace_file_error);
    }
    open_validated_mobile_workspace_root(candidate, roots)
}

fn open_validated_mobile_workspace_root(
    candidate: &str,
    roots: Vec<String>,
) -> HostResult<WorkspaceFileRoot> {
    let candidate_root = open_workspace_file_root(candidate).map_err(workspace_file_error)?;
    let known_roots = roots
        .into_iter()
        .filter_map(|root| open_workspace_file_root(&root).ok())
        .map(|root| root.canonical_path().to_path_buf())
        .collect();
    validated_mobile_workspace_root(candidate_root.canonical_path(), known_roots).map_err(
        |error| {
            HostError::state(format!(
                "Codex working directory is unavailable: {} ({error})",
                Path::new(candidate).display()
            ))
        },
    )?;
    Ok(candidate_root)
}

fn validated_mobile_workspace_root(candidate: &Path, roots: Vec<PathBuf>) -> HostResult<String> {
    let root = roots
        .into_iter()
        .filter(|root| candidate.starts_with(root))
        .max_by_key(|root| root.components().count())
        .ok_or_else(|| HostError::state("outside known workspaces"))?;
    let relative = candidate
        .strip_prefix(&root)
        .map_err(|_| HostError::state("outside known workspaces"))?;
    if is_protected_workspace_path(relative) {
        return Err(HostError::state("protected workspace metadata"));
    }
    Ok(candidate.to_string_lossy().into_owned())
}

fn workspace_file_error(error: alera_core::workspace_files::WorkspaceFileError) -> HostError {
    HostError::state(error.to_string())
}

#[cfg(test)]
#[path = "mobile_workspace_test_fixture.rs"]
mod mobile_workspace_test_fixture;

#[cfg(all(test, unix))]
#[path = "mobile_workspace_file_requests_platform_tests.rs"]
mod platform_tests;

#[cfg(test)]
mod tests {
    use super::super::actor_test_harness::test_actor;
    use super::super::request_route_policy::MobileWorkspaceFileOperation;
    use super::{
        MAX_MOBILE_GIT_DIFF_BYTES, absolute_workspace_file_target, mobile_git_full_context,
        mutate_mobile_git_stage, prompt_attachment_root, validated_mobile_workspace_root,
        workspace_git_compare, workspace_git_history, workspace_git_patch,
        workspace_git_patch_with_context, workspace_git_revision_patch,
        workspace_git_revision_patch_with_context, workspace_git_status, workspace_reviewed_staged_patch,
    };
    use serde_json::json;
    use std::collections::HashMap;
    use std::path::Path;

    #[test]
    fn mobile_write_notifications_require_success_and_explicit_scope() {
        use MobileWorkspaceFileOperation::*;
        use super::changed_mobile_workspace;
        let payload = json!({ "workspaceId": "workspace-1" });
        let ok = Ok(json!({}));
        assert_eq!(changed_mobile_workspace(WorkspaceFileWrite, &payload, &ok).as_deref(), Some("workspace-1"));
        assert_eq!(changed_mobile_workspace(WorkspaceGitStageBatch, &payload, &ok).as_deref(), Some("workspace-1"));
        for operation in [WorkspaceDirectoryList, WorkspaceFileRead, WorkspaceContentNext,
            WorkspaceGitStatus, WorkspaceGitDiscardReview, WorkspaceUploadChunk] {
            assert!(changed_mobile_workspace(operation, &payload, &ok).is_none());
        }
        assert!(changed_mobile_workspace(WorkspaceFileCreate, &json!({}), &ok).is_none());
        assert!(changed_mobile_workspace(WorkspaceFileCreate, &json!({ "workspaceId": "" }), &ok).is_none());
        let failed = Err(super::HostError::state("failed"));
        assert!(changed_mobile_workspace(WorkspaceFileWrite, &payload, &failed).is_none());
    }

    #[tokio::test]
    async fn mobile_git_status_root_candidates_use_path_only_and_preserve_active_filter() {
        use alera_core::runtime::{RuntimeStore, Workspace, WorkspaceKind, WorkspaceStatus, LOCAL_HOST_ID};
        let directory = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(&directory.path().join("runtime")).await.unwrap();
        let root = directory.path().join("repository");
        std::fs::create_dir(&root).unwrap();
        let root = dunce::canonicalize(&root).unwrap();
        let head = {
            let repo = git2::Repository::init(&root).unwrap();
            std::fs::write(root.join("tracked.txt"), "original\n").unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("tracked.txt")).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
            let head = repo.commit(Some("refs/heads/main"), &signature, &signature, "initial", &tree, &[]).unwrap();
            repo.set_head("refs/heads/main").unwrap();
            head.to_string()
        };
        std::fs::write(root.join("tracked.txt"), "modified\n").unwrap();
        std::fs::write(root.join("new.txt"), "untracked\n").unwrap();
        let root_path = root.to_string_lossy().into_owned();
        let now = chrono::Utc::now();
        let removed = directory.path().join("removed");
        std::fs::create_dir(&removed).unwrap();
        git2::Repository::init(&removed).unwrap();
        let removed_path = removed.to_string_lossy().into_owned();
        for i in 0..99 {
            let id = format!("ws-{i:03}");
            let path = match i {
                0 => root_path.clone(),
                98 => removed_path.clone(),
                _ => directory.path().join(format!("other-{i:03}")).to_string_lossy().into_owned(),
            };
            store.upsert_workspace(Workspace {
                id: id.clone(), instance_id: format!("instance-{id}"), host_id: LOCAL_HOST_ID.into(),
                project_id: "project".into(), name: id, branch: (i == 0).then(|| "main".into()),
                path, created_at: now, updated_at: now,
                kind: WorkspaceKind::Linked,
                status: if i == 98 { WorkspaceStatus::Removed } else { WorkspaceStatus::Active },
                source_branch: None, reuses_existing_branch: false, is_pinned: false,
                tag_ids: vec![], tag_names: vec![], section_id: None, parent_workspace_id: None,
                child_count: 0, archived_at: None,
            }).await.unwrap();
        }
        let mut legacy = super::known_workspace_paths(&store).await.unwrap();
        legacy.sort_unstable();
        assert_eq!(legacy.len(), 98);
        assert_eq!(store.git_status_root_candidates(&root_path).await.unwrap(), vec![root_path.clone()]);
        for candidate in [&removed_path, &format!("{root_path}/nested"), &root_path.to_ascii_uppercase()] {
            if candidate == &root_path { continue; }
            let mut paths = store.git_status_root_candidates(candidate).await.unwrap();
            paths.sort_unstable();
            assert_eq!(paths, legacy);
        }
        assert!(!legacy.contains(&removed_path));
        let full = super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-000"})).await.unwrap();
        assert_eq!(full["items"], workspace_git_status(&root).unwrap()["items"]);
        assert!(full["items"].as_array().unwrap().iter().any(|row| row["relativePath"] == "new.txt" && row["untracked"] == true));
        assert!(super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-098"})).await.is_err());
        // A client with room for a longer list gets all of it. Others keep
        // the default, also right after such a read.
        for i in 0..230 {
            std::fs::write(root.join(format!("many-{i:03}.txt")), "x").unwrap();
        }
        let long = super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-000", "maxItems": 5000})).await.unwrap();
        assert!(long["items"].as_array().unwrap().len() > 230);
        assert_eq!(long["truncated"], false);
        let short = super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-000", "statusScope": "preview"})).await.unwrap();
        assert!(short["items"].as_array().unwrap().len() <= 200);
        let short = super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-000"})).await.unwrap();
        assert_eq!(short["items"].as_array().unwrap().len(), 200);
        assert_eq!(short["truncated"], true);
        for bad in [json!(0), json!(5001), json!("9")] {
            assert!(super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-000", "maxItems": bad})).await.is_err());
        }
        assert!(super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-000", "maxItems": 300, "listDeltaV1": true})).await.is_err());
        for i in 0..230 {
            std::fs::remove_file(root.join(format!("many-{i:03}.txt"))).unwrap();
        }
        // Run the real handlers, not just the root selection helper. A
        // removed workspace must not become readable through any new route.
        for workspace_id in ["ws-000", "ws-098"] {
            let diff_request = json!({"workspaceId": workspace_id, "relativePath": "tracked.txt"});
            let history_request = json!({"workspaceId": workspace_id, "limit": 10});
            let comparison_request = json!({"workspaceId": workspace_id, "targetCommit": head});
            let revision_request = json!({"workspaceId": workspace_id, "targetCommit": head, "relativePath": "tracked.txt"});
            let file_history_request = json!({"workspaceId": workspace_id, "relativePath": "tracked.txt", "limit": 10});
            let branch_compare_request = json!({"workspaceId": workspace_id, "relativePath": "tracked.txt", "mode": "branches"});
            let blame_request = json!({"workspaceId": workspace_id, "relativePath": "tracked.txt", "mode": "lines", "version": "head"});
            let branch_request = json!({"workspaceId": workspace_id});
            let results = [
                super::read_mobile_workspace_diff(&store, &diff_request).await,
                super::read_mobile_workspace_git_history(&store, &history_request).await,
                super::read_mobile_workspace_git_comparison(&store, &comparison_request).await,
                super::read_mobile_workspace_git_revision_patch(&store, &revision_request).await,
                super::mobile_workspace_git_file_history::read(&store, &file_history_request).await,
                super::mobile_workspace_git_file_compare::read(&store, &branch_compare_request).await,
                super::mobile_workspace_git_blame::read(&store, &blame_request).await,
                super::mobile_workspace_git_branches::handle(&store, MobileWorkspaceFileOperation::WorkspaceGitBranchList, &branch_request).await,
            ];
            if workspace_id == "ws-098" {
                assert!(results.iter().all(|result| result.is_err()));
                continue;
            }
            let [diff, history, comparison, revision, file_history, branch_compare, blame, branches] =
                results.map(|result| result.unwrap());
            assert_eq!(diff, workspace_git_patch(&root, "tracked.txt").unwrap());
            assert_eq!(history["commits"], workspace_git_history(&root, 10).unwrap()["commits"]);
            assert_eq!(comparison, workspace_git_compare(&root, None, &head).unwrap());
            assert_eq!(revision, workspace_git_revision_patch(&root, None, &head, "tracked.txt").unwrap());
            assert_eq!(file_history["commits"][0]["id"], head);
            assert_eq!(branch_compare["currentBranch"], "main");
            assert_eq!(blame["lines"][0]["commitId"], head);
            let main = branches["items"].as_array().unwrap().iter()
                .find(|row| row["name"] == "main").unwrap();
            assert_eq!(main["workspaceId"], "ws-000");
            assert_eq!(main["protected"], true);
        }
        let mut old_time = std::time::Duration::ZERO;
        let mut new_time = std::time::Duration::ZERO;
        for round in 0..5 {
            for exact in [round % 2 == 0, round % 2 != 0] {
                let start = std::time::Instant::now();
                if exact {
                    assert_eq!(store.git_status_root_candidates(&root_path).await.unwrap(), vec![root_path.clone()]);
                    new_time += start.elapsed();
                } else {
                    assert_eq!(super::known_workspace_paths(&store).await.unwrap().len(), 98);
                    old_time += start.elapsed();
                }
            }
        }
        eprintln!("Git status root catalog (98 active registrations, 5 rounds): legacy {:?}, path-only {:?}", old_time / 5, new_time / 5);
    }

    #[test]
    fn mobile_git_status_registered_root_fast_path_preserves_boundaries() {
        let directory = tempfile::tempdir().unwrap();
        let base = directory.path();
        let registered = base.join("registered");
        let nested = registered.join("src");
        let protected = registered.join(".git");
        let outside = base.join("outside");
        for path in [&nested, &protected, &outside] {
            std::fs::create_dir_all(path).unwrap();
        }
        let path = |value: &Path| value.to_string_lossy().into_owned();
        let mut roots = vec![path(&registered)];
        for i in 0..96 {
            let other = base.join(format!("other-{i:03}"));
            std::fs::create_dir(&other).unwrap();
            roots.push(path(&other));
        }
        let missing = base.join("missing");
        roots.push(path(&missing));
        for candidate in [&registered, &nested, &protected, &outside, &missing] {
            let slow = super::open_validated_mobile_workspace_root(&path(candidate), roots.clone());
            let fast = super::open_mobile_git_read_root(&path(candidate), roots.clone());
            assert_eq!(slow.is_ok(), fast.is_ok(), "{candidate:?}");
            if let (Ok(slow), Ok(fast)) = (slow, fast) {
                assert_eq!(slow.canonical_path(), fast.canonical_path());
            }
        }
        assert!(super::open_mobile_git_read_root(&path(&protected), roots.clone()).is_err());
        assert!(super::open_mobile_git_read_root(&path(&outside), roots.clone()).is_err());
        assert!(super::open_mobile_git_read_root(&path(&missing), roots.clone()).is_err());
        // Alternate the order to reduce warm-cache bias; do not assert timing.
        let mut legacy = std::time::Duration::ZERO;
        let mut fast = std::time::Duration::ZERO;
        let candidate = path(&registered);
        for i in 0..8 {
            for use_fast in [i % 2 == 0, i % 2 != 0] {
                let start = std::time::Instant::now();
                if use_fast {
                    super::open_mobile_git_read_root(&candidate, roots.clone()).unwrap();
                    fast += start.elapsed();
                } else {
                    super::open_validated_mobile_workspace_root(&candidate, roots.clone()).unwrap();
                    legacy += start.elapsed();
                }
            }
        }
        eprintln!("Git status root validation ({} registered paths, 8 iterations): legacy {:?}, exact {:?}",
            roots.len(), legacy / 8, fast / 8);
    }

    #[test]
    fn mobile_git_full_context_is_opt_in_bounded_and_exact_path_scoped() {
        assert!(!mobile_git_full_context(&json!({})).unwrap());
        assert!(mobile_git_full_context(&json!({"fullContext": true})).unwrap());
        assert!(mobile_git_full_context(&json!({"fullContext": 1000000})).is_err());

        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let signature = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let path = Path::new("notes.txt");
        let before = format!(
            "FIRST\n{}before\n{}LAST\n",
            "context\n".repeat(12),
            "tail\n".repeat(12)
        );
        let after = before.replace("before", "after");
        std::fs::write(root.join(path), &before).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let first = repo
            .commit(Some("HEAD"), &signature, &signature, "first", &tree, &[])
            .unwrap();
        drop(tree);
        std::fs::write(root.join(path), &after).unwrap();

        let normal = workspace_git_patch(&root, "notes.txt").unwrap();
        assert_eq!(normal["fullContext"], false);
        assert!(!normal["patch"].as_str().unwrap().contains(" FIRST"));
        let full = workspace_git_patch_with_context(&root, "notes.txt", true).unwrap();
        assert_eq!(full["fullContext"], true);
        assert_eq!(full["truncated"], false);
        let text = full["patch"].as_str().unwrap();
        assert!(text.contains(" FIRST") && text.contains(" LAST"));
        assert!(text.contains("-before") && text.contains("+after"));
        assert!(workspace_git_patch_with_context(&root, "../outside.txt", true).is_err());
        assert!(workspace_git_patch_with_context(&root, ".git/config", true).is_err());

        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parent = repo.find_commit(first).unwrap();
        let second = repo
            .commit(
                Some("HEAD"),
                &signature,
                &signature,
                "second",
                &tree,
                &[&parent],
            )
            .unwrap();
        let revision = workspace_git_revision_patch_with_context(
            &root,
            Some(&first.to_string()),
            &second.to_string(),
            "notes.txt",
            true,
        )
        .unwrap();
        assert_eq!(revision["fullContext"], true);
        assert!(revision["patch"].as_str().unwrap().contains(" FIRST"));
        assert!(revision["patch"].as_str().unwrap().contains(" LAST"));

        // Expanding the context never increases the existing output budget.
        std::fs::write(
            root.join(path),
            format!("{}changed\n", "large context line\n".repeat(40000)),
        )
        .unwrap();
        let bounded = workspace_git_patch_with_context(&root, "notes.txt", true).unwrap();
        assert_eq!(bounded["truncated"], true);
        assert!(bounded["patch"].as_str().unwrap().len() <= MAX_MOBILE_GIT_DIFF_BYTES);
    }

    #[test]
    fn mobile_git_compare_returns_changed_files_and_rejects_unreachable_commits() {
        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let signature = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
        let file = Path::new("notes.txt");
        std::fs::write(directory.path().join(file), "before\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(file).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let first = repo
            .commit(Some("HEAD"), &signature, &signature, "first", &tree, &[])
            .unwrap();
        drop(tree);
        std::fs::write(directory.path().join(file), "after\n").unwrap();
        std::fs::write(directory.path().join("extra.txt"), "new\n").unwrap();
        index.add_path(file).unwrap();
        index.add_path(Path::new("extra.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let previous = repo.find_commit(first).unwrap();
        let second = repo
            .commit(
                Some("HEAD"),
                &signature,
                &signature,
                "second",
                &tree,
                &[&previous],
            )
            .unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let changed =
            workspace_git_compare(&root, Some(&first.to_string()), &second.to_string()).unwrap();
        let files = changed["items"].as_array().unwrap();
        assert_eq!(files.len(), 2);
        assert!(
            files
                .iter()
                .any(|file| file["relativePath"] == "notes.txt" && file["status"] == "modified")
        );
        assert!(
            files
                .iter()
                .any(|file| file["relativePath"] == "extra.txt" && file["status"] == "added")
        );
        assert_eq!(changed["truncated"], false);
        let first_changes = workspace_git_compare(&root, None, &first.to_string()).unwrap();
        assert_eq!(first_changes["items"][0]["status"], "added");
        let reversed =
            workspace_git_compare(&root, Some(&second.to_string()), &first.to_string()).unwrap();
        assert!(
            reversed["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|file| file["status"] == "deleted")
        );

        let patch = workspace_git_revision_patch(
            &root,
            Some(&first.to_string()),
            &second.to_string(),
            "notes.txt",
        )
        .unwrap();
        assert!(patch["patch"].as_str().unwrap().contains("-before"));
        assert!(patch["patch"].as_str().unwrap().contains("+after"));
        assert_eq!(patch["truncated"], false);
        let root_patch =
            workspace_git_revision_patch(&root, None, &first.to_string(), "notes.txt").unwrap();
        assert!(root_patch["patch"].as_str().unwrap().contains("+before"));
        assert!(
            workspace_git_revision_patch(
                &root,
                Some(&first.to_string()),
                &second.to_string(),
                "../notes.txt"
            )
            .is_err()
        );
        assert!(
            workspace_git_revision_patch(
                &root,
                Some(&first.to_string()),
                &second.to_string(),
                ".git/config"
            )
            .is_err()
        );
        assert!(
            workspace_git_revision_patch(
                &root,
                Some(&first.to_string()),
                &second.to_string(),
                "notes*.txt"
            )
            .is_err()
        );

        let unattached = repo
            .commit(None, &signature, &signature, "unreachable", &tree, &[])
            .unwrap();
        assert!(
            workspace_git_compare(&root, Some(&unattached.to_string()), &second.to_string())
                .is_err()
        );
        assert!(
            workspace_git_compare(&root, Some("refs/heads/main"), &second.to_string()).is_err()
        );
        assert!(workspace_git_compare(&root, Some(&first.to_string()), "deadbeef").is_err());
        assert!(
            workspace_git_revision_patch(
                &root,
                Some(&unattached.to_string()),
                &second.to_string(),
                "notes.txt"
            )
            .is_err()
        );
    }

    #[test]
    fn mobile_git_branch_history_and_diff_are_scoped_to_actual_refs() {
        use super::{
            MobileGitBranchScope, workspace_git_compare_scoped, workspace_git_history_scoped,
            workspace_git_revision_patch_scoped,
        };
        use serde_json::Value;
        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let path = Path::new("notes.txt");
        let sig = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
        let mut index = repo.index().unwrap();
        let mut make_tree = |content: &str| {
            std::fs::write(root.join(path), content).unwrap();
            index.add_path(path).unwrap();
            index.write().unwrap();
            repo.find_tree(index.write_tree().unwrap()).unwrap()
        };
        let tree = make_tree("base\n");
        let base = repo
            .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        let parent = repo.find_commit(base).unwrap();
        let local = repo
            .commit(None, &sig, &sig, "local", &make_tree("local\n"), &[&parent])
            .unwrap();
        let remote = repo
            .commit(
                None,
                &sig,
                &sig,
                "remote",
                &make_tree("remote\n"),
                &[&parent],
            )
            .unwrap();
        let hidden = repo
            .commit(None, &sig, &sig, "tag only", &make_tree("tag\n"), &[])
            .unwrap();
        repo.reference("refs/heads/feature/local", local, true, "test")
            .unwrap();
        repo.reference("refs/remotes/origin/feature/remote", remote, true, "test")
            .unwrap();
        repo.reference_symbolic(
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/feature/remote",
            true,
            "test",
        )
        .unwrap();
        repo.reference("refs/tags/hidden", hidden, true, "test")
            .unwrap();
        let ids = |history: &Value| {
            history["commits"]
                .as_array()
                .unwrap()
                .iter()
                .map(|commit| commit["id"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let head = workspace_git_history(&root, 100).unwrap();
        assert_eq!(ids(&head), vec![base.to_string()]);
        let all = workspace_git_history_scoped(&root, 100, MobileGitBranchScope::All, &[]).unwrap();
        let all_ids = ids(&all);
        assert_eq!(all_ids.len(), 3);
        assert_eq!(all_ids.last().unwrap(), &base.to_string());
        assert!(all_ids.contains(&local.to_string()) && all_ids.contains(&remote.to_string()));
        assert_eq!(all["branchScope"], "all");
        assert_eq!(all["refs"].as_array().unwrap().len(), 3);
        assert!(!all["refs"].to_string().contains("origin/HEAD"));
        assert_eq!(all["truncated"], false);
        let recent =
            workspace_git_history_scoped(&root, 1, MobileGitBranchScope::All, &[]).unwrap();
        assert_eq!(recent["truncated"], true);
        assert_eq!(ids(&recent).len(), 1);
        let local_history =
            workspace_git_history_scoped(&root, 100, MobileGitBranchScope::Local, &[]).unwrap();
        assert_eq!(
            ids(&local_history),
            vec![local.to_string(), base.to_string()]
        );
        let remote_history =
            workspace_git_history_scoped(&root, 100, MobileGitBranchScope::Remote, &[]).unwrap();
        assert_eq!(
            ids(&remote_history),
            vec![remote.to_string(), base.to_string()]
        );
        assert_eq!(remote_history["refs"][0]["remote"], true);
        let favorites = workspace_git_history_scoped(
            &root,
            100,
            MobileGitBranchScope::Favorites,
            &["feature/local".into(), "missing".into()],
        )
        .unwrap();
        assert_eq!(ids(&favorites), vec![local.to_string(), base.to_string()]);
        assert_eq!(favorites["refs"][0]["favorite"], true);
        let empty =
            workspace_git_history_scoped(&root, 100, MobileGitBranchScope::Favorites, &[]).unwrap();
        assert!(ids(&empty).is_empty());
        // Many aliases of HEAD must not change the traversed commits, and
        // favorite lookup must retain exact local-name semantics.
        for n in 0..128 {
            repo.reference(&format!("refs/heads/alias/{n:03}"), base, true, "test")
                .unwrap();
        }
        let favorite_names = vec!["feature/local".into(), "feature/local".into(),
            "alias/007".into(), "origin/feature/remote".into(), "missing".into()];
        let aliases = workspace_git_history_scoped(&root, 100, MobileGitBranchScope::All, &favorite_names).unwrap();
        let alias_ids = ids(&aliases);
        assert_eq!(alias_ids.len(), 3);
        assert_eq!(alias_ids.last().unwrap(), &base.to_string());
        assert!(alias_ids.contains(&local.to_string()) && alias_ids.contains(&remote.to_string()));
        let rows = aliases["refs"].as_array().unwrap();
        assert_eq!(rows.len(), 131);
        let favorites = rows.iter().filter(|row| row["favorite"] == true)
            .map(|row| row["name"].as_str().unwrap()).collect::<std::collections::HashSet<_>>();
        assert_eq!(favorites, std::collections::HashSet::from(["feature/local", "alias/007"]));
        let favorites = workspace_git_history_scoped(&root, 100, MobileGitBranchScope::Favorites, &favorite_names).unwrap();
        assert_eq!(ids(&favorites), vec![local.to_string(), base.to_string()]);
        assert_eq!(favorites["refs"].as_array().unwrap().len(), 2);
        assert!(
            workspace_git_compare(&root, Some(&base.to_string()), &remote.to_string()).is_err()
        );
        let comparison = workspace_git_compare_scoped(
            &root,
            Some(&local.to_string()),
            &remote.to_string(),
            true,
        )
        .unwrap();
        assert_eq!(comparison["includeBranches"], true);
        assert_eq!(comparison["items"][0]["relativePath"], "notes.txt");
        let patch = workspace_git_revision_patch_scoped(
            &root,
            Some(&local.to_string()),
            &remote.to_string(),
            "notes.txt",
            true,
            true,
        )
        .unwrap();
        assert_eq!(patch["includeBranches"], true);
        assert!(patch["patch"].as_str().unwrap().contains("+remote"));
        assert!(workspace_git_compare_scoped(&root, None, &hidden.to_string(), true).is_err());
        assert!(workspace_git_compare_scoped(&root, None, "refs/tags/hidden", true).is_err());
        assert!(
            workspace_git_revision_patch_scoped(
                &root,
                None,
                &hidden.to_string(),
                "notes.txt",
                false,
                true
            )
            .is_err()
        );
        // Only an explicitly reviewed exact tag unlocks tag-only history and
        // comparisons. The original branch-scoped requests remain unchanged.
        let tag = json!({"name":"hidden","objectOid":hidden.to_string(),"commitOid":hidden.to_string()});
        use super::{MobileGitHistoryPage, workspace_git_history_page};
        let selected = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"selectedTag":tag}), MobileGitBranchScope::All
        ).unwrap();
        let tag_history = workspace_git_history_page(&root, 1, MobileGitBranchScope::All, &[], &selected).unwrap();
        assert_eq!(ids(&tag_history), vec![hidden.to_string()]);
        assert_eq!(tag_history["selectedTag"], tag);
        assert_eq!(tag_history["refs"][0]["name"], "tag: hidden");
        let parsed_tag = selected.selected_tag.as_ref().unwrap();
        let comparison = super::workspace_git_compare_with_tag(&root,None,&hidden.to_string(),false,Some(parsed_tag)).unwrap();
        assert_eq!(comparison["selectedTag"],tag);
        let patch = super::workspace_git_revision_patch_with_tag(&root,None,&hidden.to_string(),"notes.txt",false,false,Some(parsed_tag)).unwrap();
        assert!(patch["patch"].as_str().unwrap().contains("+tag"));
        assert!(MobileGitHistoryPage::from_payload(&json!({"paged":true,"selectedTag":tag,"selectedBranch":{"name":"main","remote":false}}),MobileGitBranchScope::All).is_err());
        repo.reference("refs/tags/hidden",base,true,"moved").unwrap();
        assert!(workspace_git_history_page(&root, 100, MobileGitBranchScope::All, &[], &selected).is_err());
        assert!(super::workspace_git_compare_with_tag(&root,None,&hidden.to_string(),false,Some(parsed_tag)).is_err());
        assert!(
            MobileGitBranchScope::from_payload(&json!({"branchScope":"refs/heads/main"})).is_err()
        );
    }

    #[test]
    fn mobile_git_history_pages_preserve_prefix_and_detect_ref_changes() {
        use super::{MobileGitBranchScope, MobileGitHistoryPage, workspace_git_history_page};
        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let sig = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
        let tree_id = repo.treebuilder(None).unwrap().write().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let mut tip = repo
            .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        for n in 1..105 {
            let parent = repo.find_commit(tip).unwrap();
            tip = repo
                .commit(
                    Some("HEAD"),
                    &sig,
                    &sig,
                    &format!("commit {n}"),
                    &tree,
                    &[&parent],
                )
                .unwrap();
        }
        repo.reference("refs/remotes/origin/topic", tip, true, "test")
            .unwrap();
        let scope = MobileGitBranchScope::All;
        let selection = json!({"name":"origin/topic","remote":true});
        let initial = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"selectedBranch":selection}),
            scope,
        )
        .unwrap();
        let first = workspace_git_history_page(&root, 60, scope, &[], &initial).unwrap();
        assert_eq!(first["paged"], true);
        assert_eq!(first["selectedBranch"], selection);
        assert_eq!(first["refs"].as_array().unwrap().len(), 1);
        assert_eq!(first["commits"].as_array().unwrap().len(), 60);
        assert_eq!(first["nextCursor"]["offset"], 60);
        let next = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"selectedBranch":selection,"cursor":first["nextCursor"]}),
            scope,
        )
        .unwrap();
        let last = workspace_git_history_page(&root, 100, scope, &[], &next).unwrap();
        assert_eq!(last["commits"].as_array().unwrap().len(), 45);
        assert_eq!(last["truncated"], false);
        assert!(last["nextCursor"].is_null());
        assert_eq!(first["commits"][59]["parents"][0], last["commits"][0]["id"]);
        // Both partial and terminal histories can be revalidated without
        // sending any commit objects back to the phone.
        assert_eq!(first["snapshot"]["count"], 60);
        assert_eq!(last["snapshot"]["count"], 105);
        for page in [&first, &last] {
            let verify = MobileGitHistoryPage::from_payload(
                &json!({"paged":true,"selectedBranch":selection,"knownSnapshot":page["snapshot"]}),
                scope,
            ).unwrap();
            let confirmed = workspace_git_history_page(&root, 60, scope, &[], &verify).unwrap();
            assert_eq!(confirmed["unchanged"], true);
            assert_eq!(confirmed["snapshot"], page["snapshot"]);
            assert_eq!(confirmed["nextCursor"], page["nextCursor"]);
            assert_eq!(confirmed["truncated"], page["truncated"]);
            assert!(confirmed["commits"].as_array().unwrap().is_empty());
        }
        let verify = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"selectedBranch":selection,"knownSnapshot":last["snapshot"]}),
            scope,
        ).unwrap();
        let mut bad_proof = last["snapshot"].clone();
        bad_proof["fingerprint"] = json!("0".repeat(64));
        let wrong_proof = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"selectedBranch":selection,"knownSnapshot":bad_proof}),
            scope,
        ).unwrap();
        let fallback = workspace_git_history_page(&root, 60, scope, &[], &wrong_proof).unwrap();
        assert!(fallback["unchanged"].is_null());
        assert_eq!(fallback["commits"], first["commits"]);
        assert!(MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"cursor":first["nextCursor"],"knownSnapshot":last["snapshot"]}), scope
        ).is_err());
        bad_proof["count"] = json!(1001);
        assert!(MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"knownSnapshot":bad_proof}), scope
        ).is_err());
        let before_bytes = serde_json::to_vec(&first).unwrap().len() + serde_json::to_vec(&last).unwrap().len();
        let confirmed = workspace_git_history_page(&root, 60, scope, &[], &verify).unwrap();
        let after_bytes = serde_json::to_vec(&confirmed).unwrap().len();
        eprintln!("History 105 commits: full pages {before_bytes} bytes; conditional confirmation {after_bytes} bytes");
        assert!(after_bytes * 10 < before_bytes);
        // Negotiate delta separately, preserving compatibility with the old
        // unchanged-only snapshot path above.
        let delta_first = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"historyDeltaV1":true,"selectedBranch":selection}), scope
        ).unwrap();
        let first_delta = workspace_git_history_page(&root, 60, scope, &[], &delta_first).unwrap();
        let delta_next = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"historyDeltaV1":true,"selectedBranch":selection,"cursor":first_delta["nextCursor"]}), scope
        ).unwrap();
        let last_delta = workspace_git_history_page(&root, 100, scope, &[], &delta_next).unwrap();
        assert_eq!(last_delta["snapshot"], last["snapshot"]);
        let delta_refresh = |proof: &serde_json::Value| MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"historyDeltaV1":true,"selectedBranch":selection,"knownSnapshot":proof}), scope
        ).unwrap();
        let changed = repo
            .commit(
                None,
                &sig,
                &sig,
                "new tip",
                &tree,
                &[&repo.find_commit(tip).unwrap()],
            )
            .unwrap();
        repo.reference("refs/remotes/origin/topic", changed, true, "test")
            .unwrap();
        let refreshed = workspace_git_history_page(&root, 60, scope, &[], &verify).unwrap();
        assert!(refreshed["unchanged"].is_null());
        assert_eq!(refreshed["commits"].as_array().unwrap().len(), 60);
        assert_eq!(refreshed["commits"][0]["id"], changed.to_string());
        assert_ne!(refreshed["snapshot"]["rootsFingerprint"], last["snapshot"]["rootsFingerprint"]);
        let updated = workspace_git_history_page(&root, 60, scope, &[], &delta_refresh(&last_delta["snapshot"])).unwrap();
        assert_eq!(updated["snapshot"]["count"], 106);
        assert_eq!(updated["truncated"], false);
        assert!(updated["nextCursor"].is_null());
        assert!(updated["commits"].as_array().unwrap().is_empty());
        let edits = updated["historyDelta"]["rows"].as_array().unwrap();
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0]["id"], changed.to_string());
        assert_eq!(edits[1], json!([0,105]));
        assert_eq!(updated["historyDelta"]["base"], last_delta["snapshot"]);
        let partial = workspace_git_history_page(&root, 60, scope, &[], &delta_refresh(&first_delta["snapshot"])).unwrap();
        assert_eq!(partial["snapshot"]["count"], 61);
        assert_eq!(partial["nextCursor"]["offset"], 61);
        assert_eq!(partial["historyDelta"]["rows"][1], json!([0,60]));
        let partial_next = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"historyDeltaV1":true,"selectedBranch":selection,"cursor":partial["nextCursor"]}), scope
        ).unwrap();
        let tail = workspace_git_history_page(&root, 100, scope, &[], &partial_next).unwrap();
        assert_eq!(tail["commits"], last["commits"]);
        assert_eq!(tail["snapshot"], updated["snapshot"]);
        let updated_bytes = serde_json::to_vec(&updated).unwrap().len();
        eprintln!("History new tip: 105 cached + 1 new commit; delta {updated_bytes} JSON bytes vs prior full reload {before_bytes} bytes");
        assert!(updated_bytes * 10 < before_bytes);
        let mut wrong_instance = delta_refresh(&last_delta["snapshot"]);
        wrong_instance.workspace_identity = Some("other instance".into());
        let fallback = workspace_git_history_page(&root, 60, scope, &[], &wrong_instance).unwrap();
        assert!(fallback["historyDelta"].is_null());
        assert_eq!(fallback["commits"], refreshed["commits"]);
        // Rewind removes the newly added tip without exposing it in the result.
        repo.reference("refs/remotes/origin/topic", tip, true, "rewind").unwrap();
        let rewound = workspace_git_history_page(&root, 60, scope, &[], &delta_refresh(&updated["snapshot"])).unwrap();
        assert_eq!(rewound["snapshot"], last_delta["snapshot"]);
        assert_eq!(rewound["historyDelta"]["rows"], json!([[1,105]]));
        // A disjoint rewrite falls back to a fresh first page, not stale data.
        let disjoint = repo.commit(None, &sig, &sig, "new root", &tree, &[]).unwrap();
        repo.reference("refs/remotes/origin/topic", disjoint, true, "rewrite").unwrap();
        let rewritten = workspace_git_history_page(&root, 60, scope, &[], &delta_refresh(&rewound["snapshot"])).unwrap();
        assert!(rewritten["historyDelta"].is_null());
        assert_eq!(rewritten["commits"].as_array().unwrap().len(), 1);
        assert_eq!(rewritten["commits"][0]["id"], disjoint.to_string());
        assert!(workspace_git_history_page(&root, 100, scope, &[], &next).is_err());
        let wrong = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"selectedBranch":{"name":"origin/topic","remote":false}}),
            scope,
        )
        .unwrap();
        assert!(workspace_git_history_page(&root, 60, scope, &[], &wrong).is_err());
        assert!(
            MobileGitHistoryPage::from_payload(
                &json!({"paged":true,"cursor":{"offset":1000,"fingerprint":"a".repeat(64)}}),
                scope
            )
            .is_err()
        );
        assert!(
            MobileGitHistoryPage::from_payload(&json!({"selectedBranch":selection}), scope)
                .is_err()
        );
    }

    #[test]
    fn mobile_git_history_lists_only_selected_worktree_head_and_parents() {
        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let tracked = Path::new("history.txt");
        let author = git2::Signature::now("Test User", "test@example.com").unwrap();
        std::fs::write(directory.path().join(tracked), "first\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(tracked).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let first = repo
            .commit(Some("HEAD"), &author, &author, "first commit", &tree, &[])
            .unwrap();
        drop(tree);
        std::fs::write(directory.path().join(tracked), "second\n").unwrap();
        index.add_path(tracked).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parent = repo.find_commit(first).unwrap();
        let second = repo
            .commit(
                Some("HEAD"),
                &author,
                &author,
                "second commit",
                &tree,
                &[&parent],
            )
            .unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let recent = workspace_git_history(&root, 1).unwrap();
        let list = recent["commits"].as_array().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["id"], second.to_string());
        assert_eq!(list[0]["summary"], "second commit");
        assert_eq!(list[0]["parents"][0], first.to_string());
        let complete = workspace_git_history(&root, 2).unwrap();
        assert_eq!(complete["commits"].as_array().unwrap().len(), 2);
        assert_eq!(complete["commits"][1]["id"], first.to_string());
    }

    #[test]
    fn mobile_git_stage_is_exact_file_and_unstage_preserves_working_copy() {
        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let path = Path::new("tracked.txt");
        std::fs::write(directory.path().join(path), b"old\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let author = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
        repo.commit(Some("HEAD"), &author, &author, "init", &tree, &[])
            .unwrap();
        std::fs::write(directory.path().join(path), b"edited\n").unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();

        mutate_mobile_git_stage(&root, "tracked.txt", true).unwrap();
        let staged = git2::Repository::open(&root).unwrap();
        assert!(
            staged
                .status_file(path)
                .unwrap()
                .contains(git2::Status::INDEX_MODIFIED)
        );
        mutate_mobile_git_stage(&root, "tracked.txt", false).unwrap();
        let unstaged = git2::Repository::open(&root).unwrap();
        let status = unstaged.status_file(path).unwrap();
        assert!(status.contains(git2::Status::WT_MODIFIED));
        assert!(!status.contains(git2::Status::INDEX_MODIFIED));
        assert_eq!(
            std::fs::read(directory.path().join(path)).unwrap(),
            b"edited\n"
        );

        std::fs::write(directory.path().join("new.txt"), b"new\n").unwrap();
        mutate_mobile_git_stage(&root, "new.txt", true).unwrap();
        mutate_mobile_git_stage(&root, "new.txt", false).unwrap();
        assert!(directory.path().join("new.txt").exists());
        assert!(
            git2::Repository::open(&root)
                .unwrap()
                .index()
                .unwrap()
                .get_path(Path::new("new.txt"), 0)
                .is_none()
        );

        assert!(mutate_mobile_git_stage(&root, "../outside.txt", true).is_err());
        assert!(mutate_mobile_git_stage(&root, ".git/config", true).is_err());
        assert!(mutate_mobile_git_stage(&root, "untracked-directory", true).is_err());
    }

    #[test]
    fn batch_stage_writes_once_and_preserves_worktree_on_unstage() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let repo = git2::Repository::init(&root).unwrap();
        for path in ["a.txt","b.txt"] {
            std::fs::write(root.join(path), "initial\n").unwrap();
        }
        let mut index = repo.index().unwrap();
        for path in ["a.txt","b.txt"] { index.add_path(Path::new(path)).unwrap(); }
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test","test@example.invalid").unwrap();
        repo.commit(Some("HEAD"),&sig,&sig,"initial",&tree,&[]).unwrap();
        for path in ["a.txt","b.txt"] { std::fs::write(root.join(path),"edited\n").unwrap(); }
        let original = repo.head().unwrap().peel_to_tree().unwrap().id();
        let paths = vec!["a.txt".to_owned(),"b.txt".to_owned()];
        assert!(super::mutate_mobile_git_stage_batch(&root,&["a.txt".into(),"../outside".into()],true).is_err());
        let fresh_repo = git2::Repository::open(&root).unwrap();
        let mut fresh = fresh_repo.index().unwrap();
        assert_eq!(fresh.write_tree().unwrap(),original);
        super::mutate_mobile_git_stage_batch(&root,&paths,true).unwrap();
        let changed = alera_core::git::staged_commit_snapshot(&root).unwrap();
        assert_eq!(changed.staged_files,2);
        super::mutate_mobile_git_stage_batch(&root,&paths,false).unwrap();
        assert_eq!(alera_core::git::staged_commit_snapshot(&root).unwrap().staged_files,0);
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(),"edited\n");
        assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(),"edited\n");
    }

    #[test]
    fn mobile_git_batch_unstage_reuses_head_tree_and_preserves_mixed_worktree() {
        let directory = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let repo = git2::Repository::init(&root).unwrap();
        let mut index = repo.index().unwrap();
        for i in 0..256 {
            let name = format!("file-{i:03}.txt");
            std::fs::write(root.join(&name), "initial\n").unwrap();
            index.add_path(Path::new(&name)).unwrap();
        }
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[]).unwrap();
        let initial_tree = tree.id();
        let mut paths = Vec::new();
        for i in 0..120 {
            let name = format!("file-{i:03}.txt");
            std::fs::write(root.join(&name), "staged\n").unwrap();
            index.add_path(Path::new(&name)).unwrap();
            paths.push(name);
        }
        std::fs::remove_file(root.join("file-120.txt")).unwrap();
        index.remove_path(Path::new("file-120.txt")).unwrap();
        paths.push("file-120.txt".into());
        std::fs::write(root.join("new.txt"), "new\n").unwrap();
        index.add_path(Path::new("new.txt")).unwrap();
        paths.push("new.txt".into());
        index.write().unwrap();
        let staged_tree = index.write_tree().unwrap();
        std::fs::write(root.join("file-000.txt"), "worktree only\n").unwrap();
        let observed = git2::Repository::open(&root).unwrap();
        let start = std::time::Instant::now();
        let individual = paths.iter().map(|path| observed.status_file(Path::new(path)).unwrap()).collect::<Vec<_>>();
        let individual_time = start.elapsed();
        let start = std::time::Instant::now();
        let batched = super::mobile_git_stage_statuses(&observed, &paths).unwrap();
        let batch_time = start.elapsed();
        assert_eq!(batched, individual);
        eprintln!("Git selected status: {} paths, individual {:?}, batch {:?}", paths.len(), individual_time, batch_time);
        let mut invalid = paths.clone();
        invalid.push("file-255.txt".into());
        assert!(super::mutate_mobile_git_stage_batch(&root, &invalid, false).is_err());
        let fresh = git2::Repository::open(&root).unwrap();
        assert_eq!(fresh.index().unwrap().write_tree().unwrap(), staged_tree);
        super::mutate_mobile_git_stage_batch(&root, &paths, false).unwrap();
        let fresh = git2::Repository::open(&root).unwrap();
        assert_eq!(fresh.index().unwrap().write_tree().unwrap(), initial_tree);
        assert_eq!(std::fs::read_to_string(root.join("file-000.txt")).unwrap(), "worktree only\n");
        assert_eq!(std::fs::read_to_string(root.join("file-119.txt")).unwrap(), "staged\n");
        assert!(!root.join("file-120.txt").exists());
        assert_eq!(std::fs::read_to_string(root.join("new.txt")).unwrap(), "new\n");
        let status = workspace_git_status(&root).unwrap();
        let rows = status["items"].as_array().unwrap();
        assert_eq!(rows.len(), paths.len());
        assert!(rows.iter().all(|row| row["staged"] == false && row["unstaged"] == true));
        assert_eq!(status["truncated"], false);
        eprintln!("Batch unstage: {} changed paths, {} HEAD tree entries; one shared baseline", paths.len(), 256);

        let unborn_dir = tempfile::tempdir().unwrap();
        let unborn_root = dunce::canonicalize(unborn_dir.path()).unwrap();
        let unborn = git2::Repository::init(&unborn_root).unwrap();
        let mut index = unborn.index().unwrap();
        for name in ["a.txt", "b.txt"] {
            std::fs::write(unborn_root.join(name), "new\n").unwrap();
            index.add_path(Path::new(name)).unwrap();
        }
        index.write().unwrap();
        super::mutate_mobile_git_stage_batch(&unborn_root, &["a.txt".into(), "b.txt".into()], false).unwrap();
        assert!(git2::Repository::open(&unborn_root).unwrap().index().unwrap().is_empty());
        assert!(unborn_root.join("a.txt").is_file() && unborn_root.join("b.txt").is_file());
    }

    #[test]
    fn mobile_git_batch_status_matches_literal_paths_and_rejects_invalid_selection() {
        let directory = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let repo = git2::Repository::init(&root).unwrap();
        std::fs::create_dir(root.join("nested")).unwrap();
        std::fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
        for name in ["nested/[literal].txt", "nested/l.txt", "clean.txt"] {
            std::fs::write(root.join(name), "initial\n").unwrap();
        }
        let mut index = repo.index().unwrap();
        for name in [".gitignore", "nested/[literal].txt", "nested/l.txt", "clean.txt"] {
            index.add_path(Path::new(name)).unwrap();
        }
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[]).unwrap();
        let original_tree = tree.id();
        std::fs::write(root.join("nested/[literal].txt"), "literal change\n").unwrap();
        std::fs::write(root.join("nested/l.txt"), "unselected change\n").unwrap();
        std::fs::write(root.join("nested/new.txt"), "new\n").unwrap();
        std::fs::write(root.join("ignored.txt"), "ignored\n").unwrap();
        let paths = vec!["nested/[literal].txt".into(), "nested/new.txt".into()];
        let expected = paths.iter().map(|name: &String| repo.status_file(Path::new(name)).unwrap()).collect::<Vec<_>>();
        assert_eq!(super::mobile_git_stage_statuses(&repo, &paths).unwrap(), expected);
        for invalid in ["nested", "clean.txt", "ignored.txt", "missing.txt", "../outside.txt", ".git/config", "nested/[literal].txt", "bad\0name"] {
            let selected = vec![paths[0].clone(), invalid.into()];
            assert!(super::mutate_mobile_git_stage_batch(&root, &selected, true).is_err(), "accepted {invalid:?}");
            let fresh = git2::Repository::open(&root).unwrap();
            assert_eq!(fresh.index().unwrap().write_tree().unwrap(), original_tree);
        }
        super::mutate_mobile_git_stage_batch(&root, &paths, true).unwrap();
        let fresh = git2::Repository::open(&root).unwrap();
        assert!(fresh.status_file(Path::new(&paths[0])).unwrap().contains(git2::Status::INDEX_MODIFIED));
        assert!(fresh.status_file(Path::new(&paths[1])).unwrap().contains(git2::Status::INDEX_NEW));
        let unselected = fresh.status_file(Path::new("nested/l.txt")).unwrap();
        assert!(unselected.contains(git2::Status::WT_MODIFIED));
        assert!(!unselected.contains(git2::Status::INDEX_MODIFIED));
    }

    #[test]
    fn reviewed_staged_patch_excludes_worktree_edits_and_rejects_stale_or_directory_paths() {
        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let path = Path::new("tracked.txt");
        std::fs::write(directory.path().join(path), "initial\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "init", &tree, &[]).unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        std::fs::write(root.join(path), "staged version\n").unwrap();
        mutate_mobile_git_stage(&root, "tracked.txt", true).unwrap();
        let preview = alera_core::git::staged_commit_snapshot(&root).unwrap();
        std::fs::write(root.join(path), "working-only secret\n").unwrap();
        let read = |path: &str| workspace_reviewed_staged_patch(&root, &preview.branch, &preview.head_oid, &preview.index_tree_oid, path);
        let patch = read("tracked.txt").unwrap();
        assert!(patch["patch"].as_str().unwrap().contains("+staged version"));
        assert!(!patch["patch"].as_str().unwrap().contains("working-only secret"));
        assert!(read(".git/config").is_err());
        assert!(read("../tracked.txt").is_err());
        assert!(read("missing.txt").is_err());
        mutate_mobile_git_stage(&root, "tracked.txt", true).unwrap();
        assert!(read("tracked.txt").is_err());
    }

    #[test]
    fn workspace_git_status_index_preview_skips_worktree_and_untracked_scan() {
        let directory = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let repo = git2::Repository::init(&root).unwrap();
        let mut index = repo.index().unwrap();
        for name in ["staged.txt", "mixed.txt", "unstaged.txt", "deleted.txt"] {
            std::fs::write(root.join(name), "original\n").unwrap();
            index.add_path(Path::new(name)).unwrap();
        }
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[]).unwrap();
        for name in ["staged.txt", "mixed.txt"] {
            std::fs::write(root.join(name), "staged\n").unwrap();
            index.add_path(Path::new(name)).unwrap();
        }
        std::fs::remove_file(root.join("deleted.txt")).unwrap();
        index.remove_path(Path::new("deleted.txt")).unwrap();
        index.write().unwrap();
        std::fs::write(root.join("mixed.txt"), "worktree edit\n").unwrap();
        std::fs::write(root.join("unstaged.txt"), "worktree edit\n").unwrap();
        for folder in 0..25 {
            let nested = root.join(format!("zz-untracked/{folder:02}"));
            std::fs::create_dir_all(&nested).unwrap();
            for file in 0..40 {
                std::fs::write(nested.join(format!("{file:02}.txt")), "untracked\n").unwrap();
            }
        }
        let start = std::time::Instant::now();
        let preview = super::workspace_git_status_index_preview(&repo).unwrap();
        let preview_time = start.elapsed();
        let items = preview["items"].as_array().unwrap();
        assert_eq!(items.iter().map(|item| item["relativePath"].as_str().unwrap()).collect::<Vec<_>>(),
            vec!["deleted.txt", "mixed.txt", "staged.txt"]);
        assert!(items.iter().all(|item| item["staged"] == true && item["unstaged"] == false && item["untracked"] == false));
        assert_eq!(preview["truncated"], false);
        let start = std::time::Instant::now();
        let full = workspace_git_status(&root).unwrap();
        let full_time = start.elapsed();
        let items = full["items"].as_array().unwrap();
        assert_eq!(full["truncated"], true);
        assert!(items.iter().any(|item| item["relativePath"] == "mixed.txt" && item["staged"] == true && item["unstaged"] == true));
        assert!(items.iter().any(|item| item["relativePath"] == "unstaged.txt" && item["unstaged"] == true));
        assert!(items.iter().any(|item| item["untracked"] == true));
        eprintln!("Git status first paint, 1000 untracked files: index {:?}, full {:?}", preview_time, full_time);
    }

    #[test]
    fn workspace_git_status_reports_tracked_and_untracked_changes() {
        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let path = Path::new("tracked.txt");
        std::fs::write(directory.path().join(path), "old\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.com").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "init", &tree, &[])
            .unwrap();
        std::fs::write(directory.path().join(path), "new\n").unwrap();
        std::fs::write(directory.path().join("added.txt"), "new file\n").unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let result = workspace_git_status(&root).unwrap();
        let items = result["items"].as_array().unwrap();
        assert!(
            items.iter().any(|item| {
                item["relativePath"] == "tracked.txt" && item["status"] == "modified"
            })
        );
        assert!(
            items
                .iter()
                .any(|item| { item["relativePath"] == "added.txt" && item["status"] == "added" })
        );
        assert_eq!(result["truncated"], false);
    }

    #[test]
    fn mobile_git_diff_areas_keep_staged_unstaged_and_untracked_separate() {
        use super::{MobileGitDiffArea, workspace_git_patch_scoped};
        use MobileGitDiffArea::{Staged, Unstaged, Untracked};
        assert_eq!(MobileGitDiffArea::from_payload(&json!({})).unwrap(), None);
        assert_eq!(MobileGitDiffArea::from_payload(&json!({"area":"staged"})).unwrap(), Some(Staged));
        assert!(MobileGitDiffArea::from_payload(&json!({"area":"all"})).is_err());
        assert!(MobileGitDiffArea::from_payload(&json!({"area":null})).is_err());
        let directory = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let repo = git2::Repository::init(&root).unwrap();
        let path = Path::new("change.txt");
        std::fs::write(root.join(path), "head version\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.com").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[]).unwrap();
        std::fs::write(root.join(path), "staged version\n").unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        std::fs::write(root.join(path), "worktree version\n").unwrap();
        std::fs::write(root.join("new.txt"), "untracked version\n").unwrap();
        let staged = workspace_git_patch_scoped(&root, "change.txt", false, Some(Staged)).unwrap();
        assert_eq!(staged["area"], "staged");
        let patch = staged["patch"].as_str().unwrap();
        assert!(patch.contains("-head version") && patch.contains("+staged version"));
        assert!(!patch.contains("worktree version"));
        let unstaged = workspace_git_patch_scoped(&root, "change.txt", true, Some(Unstaged)).unwrap();
        assert_eq!(unstaged["area"], "unstaged");
        let patch = unstaged["patch"].as_str().unwrap();
        assert!(patch.contains("-staged version") && patch.contains("+worktree version"));
        assert!(!patch.contains("head version"));
        let untracked = workspace_git_patch_scoped(&root, "new.txt", false, Some(Untracked)).unwrap();
        assert_eq!(untracked["area"], "untracked");
        assert!(untracked["patch"].as_str().unwrap().contains("+untracked version"));
        assert_eq!(workspace_git_patch_scoped(&root, "change.txt", false, Some(Untracked)).unwrap()["patch"], "");
        assert_eq!(workspace_git_patch_scoped(&root, "new.txt", false, Some(Unstaged)).unwrap()["patch"], "");
        assert!(workspace_git_patch_scoped(&root, ".git/config", false, Some(Staged)).is_err());
        std::fs::create_dir(root.join("nested")).unwrap();
        std::fs::write(root.join("nested/private.txt"), "other file\n").unwrap();
        let directory_patch = workspace_git_patch_scoped(&root, "nested", false, Some(Untracked));
        assert!(directory_patch.is_err() || directory_patch.unwrap()["patch"] == "");
        let status = workspace_git_status(&root).unwrap();
        assert!(status["items"].as_array().unwrap().iter().any(|item|
            item["relativePath"] == "new.txt" && item["untracked"] == true
        ));
    }

    #[test]
    fn workspace_git_patch_is_scoped_to_one_tracked_file() {
        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let relative = Path::new("change.txt");
        std::fs::write(directory.path().join(relative), "before\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        index.write().unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let signature = git2::Signature::now("Test", "test@example.com").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
            .unwrap();
        std::fs::write(directory.path().join(relative), "after\n").unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let result = workspace_git_patch(&root, "change.txt").unwrap();
        assert!(result["patch"].as_str().unwrap().contains("+after"));
        assert!(!result["truncated"].as_bool().unwrap());
        assert_eq!(result["relativePath"], "change.txt");
        assert!(workspace_git_patch(&root, "../outside.txt").is_err());
        assert!(workspace_git_patch(&root, ".git/config").is_err());
    }

    #[test]
    fn prompt_attachment_reads_are_limited_to_runtime_upload_stores() {
        let runtime = tempfile::tempdir().unwrap();
        let files = runtime.path().join("prompt-files");
        let outside = runtime.path().join("outside");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let attachment = files.join("attachment.txt");
        let unrelated = outside.join("private.txt");
        std::fs::write(&attachment, b"attachment").unwrap();
        std::fs::write(&unrelated, b"private").unwrap();

        let attachment = dunce::canonicalize(attachment).unwrap();
        let unrelated = dunce::canonicalize(unrelated).unwrap();
        assert!(prompt_attachment_root(runtime.path(), &attachment).is_ok());
        assert!(prompt_attachment_root(runtime.path(), &unrelated).is_err());
    }

    #[test]
    fn mobile_roots_reject_protected_workspace_metadata() {
        let workspace = tempfile::tempdir().unwrap();
        let metadata = workspace.path().join(".git");
        std::fs::create_dir(&metadata).unwrap();

        let error =
            validated_mobile_workspace_root(&metadata, vec![workspace.path().to_path_buf()])
                .unwrap_err();

        assert!(
            error
                .wire_message()
                .contains("protected workspace metadata")
        );
    }

    #[test]
    fn absolute_files_use_the_most_specific_known_workspace() {
        let directory = tempfile::tempdir().unwrap();
        let parent = directory.path().join("workspace");
        let nested = parent.join("packages/app");
        let file = nested.join("lib/main.dart");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"void main() {}").unwrap();
        let nested_canonical = dunce::canonicalize(&nested).unwrap();

        let (root, relative) = absolute_workspace_file_target(
            &file.to_string_lossy(),
            vec![
                parent.to_string_lossy().into_owned(),
                nested.to_string_lossy().into_owned(),
            ],
        )
        .unwrap();

        assert_eq!(root.canonical_path(), nested_canonical);
        assert_eq!(relative, Path::new("lib/main.dart").to_string_lossy());
    }

    #[test]
    fn absolute_files_outside_known_workspaces_are_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = directory.path().join("workspace");
        let outside = directory.path().join("outside.txt");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(&outside, b"outside").unwrap();

        let result = absolute_workspace_file_target(
            &outside.to_string_lossy(),
            vec![workspace.to_string_lossy().into_owned()],
        );

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn image_preview_rpc_returns_scoped_reduced_png_and_rejects_unsafe_paths() {
        use super::mobile_workspace_test_fixture::register_main_workspace;
        use super::read_mobile_workspace_image_preview;
        use alera_core::runtime::RuntimeStore;
        use base64::Engine as _;
        use base64::engine::general_purpose::STANDARD;
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("workspace");
        std::fs::create_dir(&root).unwrap();
        let path = root.join("photo.png");
        {
            let file = std::fs::File::create(&path).unwrap();
            let mut encoder = png::Encoder::new(file, 400, 200);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&vec![128; 400 * 200 * 3]).unwrap();
        }
        let size = std::fs::metadata(&path).unwrap().len();
        let store = RuntimeStore::open_for_test(&directory.path().join("runtime")).await.unwrap();
        register_main_workspace(&store, &root).await;
        let request = json!({"workspaceId": "ws", "relativePath": "photo.png",
            "sizeBytes": size, "maxEdge": 192});
        let result = read_mobile_workspace_image_preview(&store, &request).await.unwrap();
        assert_eq!(result["workspaceId"], "ws");
        assert_eq!(result["relativePath"], "photo.png");
        assert_eq!(result["sizeBytes"], size);
        assert_eq!(result["width"], 400);
        assert_eq!(result["height"], 200);
        assert_eq!(result["previewWidth"], 192);
        assert_eq!(result["previewHeight"], 96);
        assert_eq!(result["previewMimeType"], "image/png");
        let bytes = STANDARD.decode(result["bytesBase64"].as_str().unwrap()).unwrap();
        assert!(bytes.len() <= 160 * 1024);
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        for (key, value) in [
            ("workspaceId", json!("missing")),
            ("relativePath", json!("../photo.png")),
            ("relativePath", json!(path.to_string_lossy())),
            ("cwd", json!(root.to_string_lossy())),
            ("sizeBytes", json!(size + 1)),
            ("modifiedAtMs", json!(0)),
            ("maxEdge", json!(1024)),
        ] {
            let mut bad = request.clone();
            bad[key] = value;
            assert!(read_mobile_workspace_image_preview(&store, &bad).await.is_err(), "{key}");
        }
    }

    #[tokio::test]
    async fn filesystem_requests_are_parked_before_runtime_lookup() {
        let directory = tempfile::tempdir().unwrap();
        let actor = test_actor(&directory, HashMap::new(), HashMap::new()).await;

        let started = actor.start_mobile_workspace_file_request(
            1,
            1,
            MobileWorkspaceFileOperation::WorkspaceFileRead,
            "mobile.workspaceFile.read",
            &json!({
                "workspaceId": "missing",
                "relativePath": "README.md",
            }),
        );

        assert!(started.is_ok());
        tokio::task::yield_now().await;
    }

    #[test]
    fn shared_stage_unstage_contract_preserves_worktree_and_ignored_files() {
        use super::shared_stage_discard_contract as contract;

        contract::run_stage_unstage_batch_contract(|root, paths, stage| {
            super::mutate_mobile_git_stage_batch(root, paths, stage).unwrap();
        });
    }

    #[test]
    fn shared_single_file_stage_unstage_contract_preserves_worktree_and_ignored_files() {
        use super::shared_stage_discard_contract as contract;

        contract::run_stage_unstage_single_contract(|root, relative_path, stage| {
            super::mutate_mobile_git_stage(root, relative_path, stage).unwrap();
        });
    }

    #[test]
    fn shared_unborn_stage_unstage_contract_preserves_new_files() {
        use super::shared_stage_discard_contract as contract;

        contract::run_unborn_stage_unstage_contract(|root, relative_path, stage| {
            super::mutate_mobile_git_stage(root, relative_path, stage).unwrap();
        });
    }

    #[test]
    fn shared_rename_autocrlf_submodule_and_conflict_contracts() {
        use super::shared_stage_discard_contract as contract;

        contract::run_rename_contract(|root, paths, stage| {
            super::mutate_mobile_git_stage_batch(root, paths, stage).unwrap();
        });
        contract::run_autocrlf_contract(|root, relative_path, stage| {
            super::mutate_mobile_git_stage(root, relative_path, stage).unwrap();
        });
        contract::run_submodule_unstage_contract(|root, relative_path| {
            super::mutate_mobile_git_stage(root, relative_path, false).unwrap();
        });
        contract::run_conflict_unstage_contract(|root, relative_path| {
            super::mutate_mobile_git_stage(root, relative_path, false).is_ok()
        });
    }
}
