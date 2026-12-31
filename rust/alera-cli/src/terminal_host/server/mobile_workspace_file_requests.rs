use std::path::{Component, Path, PathBuf};

use git2::{Delta, DiffFormat, DiffOptions, Index, Oid, Repository, Status, StatusOptions};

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
#[path = "mobile_workspace_search_requests.rs"]
mod mobile_workspace_search_requests;
#[path = "mobile_workspace_read_requests.rs"]
mod mobile_workspace_read_requests;
#[path = "mobile_workspace_write_requests.rs"]
mod mobile_workspace_write_requests;
#[path = "mobile_workspace_transfer_requests.rs"]
mod mobile_workspace_transfer_requests;
#[path = "mobile_workspace_git_diff_requests.rs"]
mod mobile_workspace_git_diff_requests;
#[path = "mobile_workspace_git_status_requests.rs"]
mod mobile_workspace_git_status_requests;
#[path = "mobile_workspace_git_stage_requests.rs"]
mod mobile_workspace_git_stage_requests;
#[path = "mobile_workspace_git_history_requests.rs"]
mod mobile_workspace_git_history_requests;
#[path = "mobile_workspace_git_compare_requests.rs"]
mod mobile_workspace_git_compare_requests;
#[path = "mobile_workspace_access.rs"]
mod mobile_workspace_access;
use mobile_workspace_search_requests::*;
use mobile_workspace_read_requests::*;
use mobile_workspace_write_requests::*;
use mobile_workspace_transfer_requests::*;
use mobile_workspace_git_diff_requests::*;
use mobile_workspace_git_status_requests::*;
use mobile_workspace_git_stage_requests::*;
use mobile_workspace_git_history_requests::*;
use mobile_workspace_git_compare_requests::*;
use mobile_workspace_access::*;
pub(super) use mobile_workspace_access::validate_mobile_desktop_file;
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

#[cfg(test)]
#[path = "mobile_workspace_test_fixture.rs"]
mod mobile_workspace_test_fixture;

#[cfg(test)]
mod tests {
    use super::super::actor_test_harness::test_actor;
    use super::super::request_route_policy::MobileWorkspaceFileOperation;
    use serde_json::json;
    use std::collections::HashMap;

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
}
