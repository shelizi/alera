//! What the mobile gateway advertises to a phone and what it admits from one.
//!
//! Separate from the terminal requests themselves: this is the surface a phone
//! is allowed to see, and it grows with every mobile feature, while the
//! terminal verbs below it do not.

use crate::terminal_host::agent_profile_capabilities::{
    RUNTIME_HOST_AGENT_PROFILE_LAUNCH_IDEMPOTENCY_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_TERMINAL_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_TERMINAL_RECEIPT_CAPABILITY,
};
use crate::terminal_host::ai_assist_capabilities::{
    RUNTIME_HOST_AI_ASSIST_AGENT_TITLE_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_SPEECH_MESSAGE_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_WORKSPACE_IDENTITY_CAPABILITY,
};
use crate::terminal_host::ai_dictation_capabilities::RUNTIME_HOST_REMOTE_AI_DICTATION_CAPABILITY;
use crate::terminal_host::protocol::{
    RUNTIME_HOST_AGENT_PROFILES_CAPABILITY, RUNTIME_HOST_AGENT_PROFILE_PROMPT_LAUNCH_CAPABILITY,
    RUNTIME_HOST_AGENT_QUOTA_CLAUDE_TUI_CAPABILITY, RUNTIME_HOST_AGENT_STATUS_CAPABILITY,
    RUNTIME_HOST_AI_DICTATION_BACKENDS_CAPABILITY, RUNTIME_HOST_AI_DICTATION_CAPABILITY,
    RUNTIME_HOST_AI_DICTATION_MODELS_CAPABILITY, RUNTIME_HOST_AUTOMATIONS_CAPABILITY,
    RUNTIME_HOST_BINARY_FRAMES_CAPABILITY, RUNTIME_HOST_CAPABILITY,
    RUNTIME_HOST_CODEX_RESET_CREDITS_CAPABILITY, RUNTIME_HOST_LIFECYCLE_CAPABILITY,
    RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY, RUNTIME_HOST_MOBILE_AGENT_CONTEXT_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_HISTORY_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_HISTORY_GLOBAL_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_HISTORY_RECOVERY_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_INTERRUPT_CAPABILITY, RUNTIME_HOST_MOBILE_AGENT_QUOTA_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_QUOTA_PARTIAL_REFRESH_CAPABILITY, RUNTIME_HOST_MOBILE_CAPABILITY,
    RUNTIME_HOST_MOBILE_CLOUD_ENROLLMENT_CAPABILITY,
    RUNTIME_HOST_MOBILE_CODEX_WORKSPACE_FILES_CAPABILITY,
    RUNTIME_HOST_MOBILE_DIRECTORY_BROWSE_CAPABILITY,
    RUNTIME_HOST_MOBILE_DIRECTORY_CREATE_CAPABILITY, RUNTIME_HOST_MOBILE_GIT_BATCH_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_BRANCH_HISTORY_CAPABILITY, RUNTIME_HOST_MOBILE_GIT_COMMIT_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_COMPARE_CAPABILITY, RUNTIME_HOST_MOBILE_GIT_FAVORITES_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_FULL_CONTEXT_CAPABILITY, RUNTIME_HOST_MOBILE_GIT_HISTORY_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_HISTORY_PAGING_CAPABILITY, RUNTIME_HOST_MOBILE_GIT_STAGE_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_STASH_CAPABILITY, RUNTIME_HOST_MOBILE_GIT_SYNC_CAPABILITY,
    RUNTIME_HOST_MOBILE_HOST_TOOLS_CAPABILITY, RUNTIME_HOST_MOBILE_MUTATIONS_CAPABILITY,
    RUNTIME_HOST_MOBILE_PORTABLE_SETTINGS_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROJECT_MANAGEMENT_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROMPT_ATTACHMENT_READ_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROMPT_FILE_UPLOAD_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROMPT_IMAGE_UPLOAD_CAPABILITY,
    RUNTIME_HOST_MOBILE_SIDEBAR_PARITY_CAPABILITY, RUNTIME_HOST_MOBILE_TAB_PIN_CAPABILITY,
    RUNTIME_HOST_MOBILE_TAB_RENAME_CAPABILITY,
    RUNTIME_HOST_MOBILE_TERMINAL_ORDERED_ATTACH_CAPABILITY,
    RUNTIME_HOST_MOBILE_TERMINAL_SNAPSHOT_PREFIX_CAPABILITY,
    RUNTIME_HOST_MOBILE_TERMINAL_TITLES_CAPABILITY, RUNTIME_HOST_MOBILE_TEXT_CREATE_CAPABILITY,
    RUNTIME_HOST_MOBILE_TEXT_EDIT_CAPABILITY, RUNTIME_HOST_MOBILE_TEXT_MOVE_CAPABILITY,
    RUNTIME_HOST_MOBILE_TEXT_RENAME_CAPABILITY, RUNTIME_HOST_MOBILE_TEXT_TRASH_CAPABILITY,
    RUNTIME_HOST_MOBILE_WORKSPACE_ARCHIVE_CAPABILITY,
    RUNTIME_HOST_MOBILE_WORKSPACE_BRANCH_SWITCH_CAPABILITY,
    RUNTIME_HOST_MOBILE_WORKSPACE_FILE_DIFF_CAPABILITY,
    RUNTIME_HOST_MOBILE_WORKSPACE_GIT_STATUS_CAPABILITY, RUNTIME_HOST_RESTART_CAPABILITY,
    RUNTIME_HOST_TERMINAL_DEFERRED_INPUT_CAPABILITY, RUNTIME_HOST_TERMINAL_DRIVER_CAPABILITY,
    RUNTIME_HOST_TERMINAL_NAMED_VIEW_LEASE_CAPABILITY, RUNTIME_HOST_TERMINAL_RESTART_CAPABILITY,
    RUNTIME_HOST_WORKSPACE_SECTIONS_CAPABILITY,
};

use super::request_route_policy::request_route_policy;

/// What `mobile.hello` tells a phone this host can do.
///
/// A different list from the one `status.get` answers with, and the one the app
/// feature-detects against. Named rather than inlined so a test can assert a
/// capability is in it: features are independent of release versions and of
/// the negotiated wire range. An omission leaves phones on the older code path.
pub(super) const MOBILE_HELLO_CAPABILITIES: &[&str] = &[
    "mobileManagementAgentV1",
    "mobileManagementAttentionV1",
    "mobileManagementBotsV1",
    "mobileManagementRoomsV1",
    "mobileRemoteDispatchV1",
    "mobileRemoteResultsV1",
    "chatDiagramsV1",
    "configurationSyncV1",
    "externalAgentsV1",
    "relayAuthorizationRenewalV1",
    RUNTIME_HOST_CAPABILITY,
    RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
    RUNTIME_HOST_MOBILE_CAPABILITY,
    RUNTIME_HOST_MOBILE_CLOUD_ENROLLMENT_CAPABILITY,
    RUNTIME_HOST_MOBILE_MUTATIONS_CAPABILITY,
    RUNTIME_HOST_MOBILE_WORKSPACE_ARCHIVE_CAPABILITY,
    RUNTIME_HOST_MOBILE_WORKSPACE_BRANCH_SWITCH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_REMOTE_CHECKOUT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_BRANCH_WORKTREE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_REMOTE_WORKTREE_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROJECT_MANAGEMENT_CAPABILITY,
    RUNTIME_HOST_WORKSPACE_SECTIONS_CAPABILITY,
    RUNTIME_HOST_MOBILE_SIDEBAR_PARITY_CAPABILITY,
    RUNTIME_HOST_MOBILE_TAB_RENAME_CAPABILITY,
    RUNTIME_HOST_MOBILE_TERMINAL_TITLES_CAPABILITY,
    RUNTIME_HOST_MOBILE_TERMINAL_SNAPSHOT_PREFIX_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_TERMINAL_LARGE_SNAPSHOT_PREFIX_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_TERMINAL_HISTORY_PAGE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_TERMINAL_LINE_CHECKPOINT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_TERMINAL_PORTABLE_CHECKPOINT_CAPABILITY,
    RUNTIME_HOST_MOBILE_TERMINAL_ORDERED_ATTACH_CAPABILITY,
    RUNTIME_HOST_MOBILE_PORTABLE_SETTINGS_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_QUOTA_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_QUOTA_PARTIAL_REFRESH_CAPABILITY,
    RUNTIME_HOST_AGENT_QUOTA_CLAUDE_TUI_CAPABILITY,
    RUNTIME_HOST_CODEX_RESET_CREDITS_CAPABILITY,
    RUNTIME_HOST_MOBILE_HOST_TOOLS_CAPABILITY,
    RUNTIME_HOST_TERMINAL_DEFERRED_INPUT_CAPABILITY,
    RUNTIME_HOST_TERMINAL_DRIVER_CAPABILITY,
    RUNTIME_HOST_TERMINAL_RESTART_CAPABILITY,
    RUNTIME_HOST_TERMINAL_NAMED_VIEW_LEASE_CAPABILITY,
    RUNTIME_HOST_LIFECYCLE_CAPABILITY,
    RUNTIME_HOST_RESTART_CAPABILITY,
    RUNTIME_HOST_AGENT_STATUS_CAPABILITY,
    RUNTIME_HOST_AGENT_PROFILES_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_WORKSPACE_IDENTITY_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_AGENT_TITLE_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_SPEECH_MESSAGE_CAPABILITY,
    RUNTIME_HOST_AGENT_PROFILE_PROMPT_LAUNCH_CAPABILITY,
    RUNTIME_HOST_AGENT_PROFILE_LAUNCH_IDEMPOTENCY_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_TERMINAL_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_TERMINAL_RECEIPT_CAPABILITY,
    RUNTIME_HOST_BINARY_FRAMES_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROMPT_IMAGE_UPLOAD_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROMPT_FILE_UPLOAD_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROMPT_ATTACHMENT_READ_CAPABILITY,
    RUNTIME_HOST_MOBILE_CODEX_WORKSPACE_FILES_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_CONTENT_SEARCH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_CONTENT_CURSOR_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_FILENAME_CURSOR_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_FILENAME_REFRESH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_WATCH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_CONTENT_OPTIONS_CAPABILITY,
    RUNTIME_HOST_MOBILE_WORKSPACE_FILE_DIFF_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_COMMITTED_AI_REVIEW_PREPARE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_COMMITTED_AI_REVIEW_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKING_TREE_READING_DIFF_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_DIFF_SNAPSHOT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_DIFF_DELTA_CAPABILITY,
    RUNTIME_HOST_MOBILE_WORKSPACE_GIT_STATUS_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_STATUS_PREVIEW_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_RECENT_PREVIEW_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_STATUS_BATCH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_LIST_DELTA_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_READ_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_LINKED_READ_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_LINKED_COMMIT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_LINKED_INDEX_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_GITLINK_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_GITLINK_UNSTAGE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_SUBMODULE_CHECKOUT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_WRITE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_BRANCH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_HISTORY_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_FILE_HISTORY_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_SYNC_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_BRANCH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_STASH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_STASH_BATCH_IGNORE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_TAG_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_INTEGRATE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_RECOVERY_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REWRITE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_TAG_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_INTEGRATE_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_STAGE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_PARTIAL_STAGE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_BINDING_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_CONTENT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_COMMENT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_TASK_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_PAGING_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_RETAINED_REVIEW_DIFF_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_OPEN_HOSTED_REVIEW_DIFF_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_COMMIT_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_SYNC_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_BATCH_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_STASH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_BRANCH_MANAGE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_BRANCH_REMOTE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_CHECKOUT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_INTEGRATE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_COMMIT_ACTIONS_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HISTORY_MUTATE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_TAG_HISTORY_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_FILE_HISTORY_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_FILE_COMPARE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_FILE_LATEST_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_BLAME_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_ARCHIVE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_STASH_PREVIEW_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_STASH_MANAGE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_DISCARD_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_IGNORE_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_HISTORY_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_BRANCH_HISTORY_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_HISTORY_PAGING_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SAVED_BRANCH_HISTORY_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SAVED_BRANCH_REFRESH_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HISTORY_DELTA_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_COMPARE_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_FULL_CONTEXT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_DIFF_AREA_CAPABILITY,
    RUNTIME_HOST_MOBILE_GIT_FAVORITES_CAPABILITY,
    RUNTIME_HOST_MOBILE_TAB_PIN_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_INTERRUPT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_AGENT_ACTIVITY_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_ROOM_NOTICES_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_MANAGEMENT_ACCESS_EVENTS_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_AUTOMATIC_TAB_TITLE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_WORKSPACE_REMOVAL_REQUIRES_CLEAN_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_WORKSPACE_REMOVAL_BRANCH_CHOICE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_AGENT_STEER_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_CONTEXT_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_HISTORY_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_HISTORY_GLOBAL_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_HISTORY_RECOVERY_CAPABILITY,
    RUNTIME_HOST_MOBILE_DIRECTORY_BROWSE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_DIRECTORY_VIEW_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_ENTRY_DETAILS_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_DESKTOP_NAVIGATION_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_IMAGE_PREVIEW_CAPABILITY,
    RUNTIME_HOST_MOBILE_TEXT_EDIT_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_LANGUAGE_NAVIGATION_CAPABILITY,
    RUNTIME_HOST_MOBILE_TEXT_CREATE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_UPLOAD_CAPABILITY,
    #[cfg(any(windows, target_os = "linux"))]
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_ZIP_CAPABILITY,
    #[cfg(any(windows, target_os = "linux"))]
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_ZIP_CREATE_CAPABILITY,
    RUNTIME_HOST_MOBILE_DIRECTORY_CREATE_CAPABILITY,
    RUNTIME_HOST_MOBILE_TEXT_RENAME_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_REGULAR_RENAME_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_REGULAR_MOVE_CAPABILITY,
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_REGULAR_COPY_CAPABILITY,
    #[cfg(any(windows, target_os = "linux"))]
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_DIRECTORY_RELOCATE_CAPABILITY,
    #[cfg(any(windows, target_os = "linux"))]
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_DIRECTORY_COPY_CAPABILITY,
    #[cfg(any(windows, target_os = "linux"))]
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_NATIVE_TRASH_CAPABILITY,
    #[cfg(windows)]
    crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_CROSS_VOLUME_TRASH_CAPABILITY,
    RUNTIME_HOST_MOBILE_TEXT_MOVE_CAPABILITY,
    RUNTIME_HOST_MOBILE_TEXT_TRASH_CAPABILITY,
    RUNTIME_HOST_AUTOMATIONS_CAPABILITY,
    RUNTIME_HOST_AI_DICTATION_CAPABILITY,
    RUNTIME_HOST_AI_DICTATION_MODELS_CAPABILITY,
    RUNTIME_HOST_AI_DICTATION_BACKENDS_CAPABILITY,
    RUNTIME_HOST_REMOTE_AI_DICTATION_CAPABILITY,
];
pub(super) fn mobile_hello_capabilities(renewal_enabled: bool) -> Vec<&'static str> {
    let mut capabilities = MOBILE_HELLO_CAPABILITIES
        .iter()
        .copied()
        .filter(|capability| renewal_enabled || *capability != "relayAuthorizationRenewalV1")
        .collect::<Vec<_>>();
    if alera_core::workspace_files::WorkspaceMediaTools::discover().is_some() {
        capabilities
            .push(crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_MEDIA_PREVIEW_CAPABILITY);
    }
    capabilities
}

pub(super) fn mobile_request_allowed(request_type: &str) -> bool {
    request_route_policy(request_type).mobile_allowed
}

#[cfg(test)]
mod mobile_codex_file_surface_tests {
    use super::*;

    #[test]
    fn committed_ai_review_advertises_only_reviewed_generation_and_control() {
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_COMMITTED_AI_REVIEW_PREPARE_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_COMMITTED_AI_REVIEW_CAPABILITY
        ));
        for route in [
            "mobile.workspaceGit.aiReviewPrepare",
            "mobile.workspaceGit.aiReviewGenerate",
            "mobile.workspaceGit.aiReviewProgress",
            "mobile.workspaceGit.aiReviewCancel",
        ] {
            assert!(mobile_request_allowed(route), "{route}");
        }
        for route in [
            "mobile.workspaceGit.aiReviewExecute",
            "mobile.workspaceGit.aiReviewCommand",
            "mobile.workspaceGit.aiReviewApply",
        ] {
            assert!(!mobile_request_allowed(route));
        }
    }

    #[test]
    fn language_navigation_advertises_only_read_and_cancel_routes() {
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_LANGUAGE_NAVIGATION_CAPABILITY
        ));
        for route in [
            "mobile.workspaceLanguage.status",
            "mobile.workspaceLanguage.navigate",
            "mobile.workspaceLanguage.cancel",
        ] {
            assert!(mobile_request_allowed(route), "{route}");
        }
        for route in [
            "mobile.workspaceLanguage.configure",
            "mobile.workspaceLanguage.install",
            "mobile.workspaceLanguage.launch",
        ] {
            assert!(!mobile_request_allowed(route), "{route}");
        }
    }

    #[test]
    fn advertises_account_specific_quota_refresh_without_new_rpc() {
        assert!(MOBILE_HELLO_CAPABILITIES
            .contains(&RUNTIME_HOST_MOBILE_AGENT_QUOTA_PARTIAL_REFRESH_CAPABILITY));
        assert!(mobile_request_allowed("agentQuota.snapshot"));
    }

    #[test]
    fn advertises_and_allows_mobile_codex_file_surfaces() {
        assert!(
            MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_WORKSPACE_FILE_DIFF_CAPABILITY)
        );
        assert!(mobile_request_allowed("mobile.workspaceFile.diff"));
        assert!(MOBILE_HELLO_CAPABILITIES
            .contains(&RUNTIME_HOST_MOBILE_WORKSPACE_GIT_STATUS_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceGit.status"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_HISTORY_CAPABILITY
        ));
        assert!(mobile_request_allowed("mobile.workspaceGit.scopeHistory"));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeRevisionFiles"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeRevisionPatch"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_FILE_HISTORY_CAPABILITY
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeFileHistory"
        ));
        assert!(mobile_request_allowed("mobile.workspaceGit.scopeBlame"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_CAPABILITY
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeRemoteStatus"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_SYNC_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_BRANCH_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_STASH_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_STASH_BATCH_IGNORE_CAPABILITY));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_TAG_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_INTEGRATE_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_RECOVERY_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REWRITE_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_TAG_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_INTEGRATE_CAPABILITY));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeRemoteTagList"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeRemoteTagReview"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeRemoteTagApply"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeRecoveryState"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeRecoveryReview"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeRecoveryApply"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeIntegrateTargets"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeIntegrateReview"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeIntegrateApply"
        ));
        assert!(mobile_request_allowed("mobile.workspaceGit.scopeTagList"));
        assert!(mobile_request_allowed("mobile.workspaceGit.scopeTagReview"));
        assert!(mobile_request_allowed("mobile.workspaceGit.scopeTagApply"));
        assert!(mobile_request_allowed("mobile.workspaceGit.scopeStashList"));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeStashPreview"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeStashReview"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeStashApply"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.scopeSyncReview"
        ));
        assert!(mobile_request_allowed("mobile.workspaceGit.scopeSyncApply"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_GIT_STAGE_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceGit.stage"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_PARTIAL_STAGE_CAPABILITY
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.partialStageReview"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.partialStageApply"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_CAPABILITY
        ));
        assert!(mobile_request_allowed("mobile.workspaceGit.hostedReviews"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_BINDING_CAPABILITY));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.hostedReviewBinding"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_CONTENT_CAPABILITY));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.hostedReviewContent"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_COMMENT_CAPABILITY));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.hostedReviewComment"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_TASK_CAPABILITY
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.hostedReviewTask"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_PAGING_CAPABILITY));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.hostedReviewCommentPage"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_RETAINED_REVIEW_DIFF_CAPABILITY));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.retainedReviewDiff"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_OPEN_HOSTED_REVIEW_DIFF_CAPABILITY));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.openHostedReviewDiff"
        ));
        assert!(!mobile_request_allowed(
            "mobile.workspaceGit.hostedReviewDeleteComment"
        ));
        assert!(!mobile_request_allowed(
            "mobile.workspaceGit.hostedReviewMerge"
        ));
        assert!(!mobile_request_allowed(
            "mobile.workspaceGit.partialStagePatch"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_GIT_COMMIT_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceGit.commitPreview"));
        assert!(mobile_request_allowed("mobile.workspaceGit.commitPatch"));
        assert!(mobile_request_allowed("mobile.workspaceGit.commitMessage"));
        assert!(mobile_request_allowed("mobile.workspaceGit.commit"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_GIT_SYNC_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceGit.syncState"));
        assert!(mobile_request_allowed("mobile.workspaceGit.sync"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_GIT_BATCH_CAPABILITY));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_GIT_STASH_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceGit.stageBatch"));
        assert!(mobile_request_allowed("mobile.workspaceGit.stashList"));
        assert!(mobile_request_allowed("mobile.workspaceGit.stashSave"));
        assert!(mobile_request_allowed("mobile.workspaceGit.stashApply"));
        assert!(mobile_request_allowed("mobile.workspaceGit.stashPreview"));
        assert!(mobile_request_allowed("mobile.workspaceGit.stashDrop"));
        assert!(mobile_request_allowed("mobile.workspaceGit.branchList"));
        assert!(mobile_request_allowed("mobile.workspaceGit.branchMutate"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_BRANCH_MANAGE_CAPABILITY
        ));
        assert!(mobile_request_allowed("mobile.workspaceGit.stashPop"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_STASH_MANAGE_CAPABILITY
        ));
        assert!(mobile_request_allowed("mobile.workspaceGit.discardReview"));
        assert!(mobile_request_allowed("mobile.workspaceGit.discard"));
        assert!(MOBILE_HELLO_CAPABILITIES
            .contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_DISCARD_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceGit.ignoreReview"));
        assert!(mobile_request_allowed("mobile.workspaceGit.ignore"));
        assert!(MOBILE_HELLO_CAPABILITIES
            .contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_IGNORE_CAPABILITY));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_STASH_PREVIEW_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_GIT_HISTORY_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceGit.history"));
        assert!(mobile_request_allowed("mobile.workspaceGit.fileHistory"));
        assert!(mobile_request_allowed("mobile.workspaceGit.fileCompare"));
        assert!(mobile_request_allowed("mobile.workspaceGit.blame"));
        assert!(MOBILE_HELLO_CAPABILITIES
            .contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_BLAME_CAPABILITY));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_FILE_COMPARE_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_FILE_LATEST_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_FILE_HISTORY_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_GIT_COMPARE_CAPABILITY));
        assert!(
            MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_GIT_FULL_CONTEXT_CAPABILITY)
        );
        assert!(mobile_request_allowed("mobile.workspaceGit.compare"));
        assert!(mobile_request_allowed("mobile.workspaceGit.revisionPatch"));
        assert!(
            MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_DIRECTORY_BROWSE_CAPABILITY)
        );
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_DIRECTORY_VIEW_CAPABILITY
        ));
        assert!(mobile_request_allowed("mobile.workspaceDirectory.list"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_TEXT_EDIT_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceFile.write"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_TEXT_CREATE_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceDirectory.create"));
        assert!(
            MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_DIRECTORY_CREATE_CAPABILITY)
        );
        assert!(mobile_request_allowed("mobile.workspaceFile.create"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_TEXT_RENAME_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceFile.rename"));
        assert!(mobile_request_allowed("mobile.workspaceFile.renameReview"));
        assert!(mobile_request_allowed("mobile.workspaceFile.renameRegular"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_REGULAR_RENAME_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_REGULAR_MOVE_CAPABILITY
        ));
        assert!(mobile_request_allowed("mobile.workspaceFile.moveSelect"));
        assert!(mobile_request_allowed("mobile.workspaceFile.moveReview"));
        assert!(mobile_request_allowed("mobile.workspaceFile.moveRegular"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_REGULAR_COPY_CAPABILITY
        ));
        assert!(mobile_request_allowed("mobile.workspaceFile.copySelect"));
        assert!(mobile_request_allowed("mobile.workspaceFile.copyReview"));
        assert!(mobile_request_allowed("mobile.workspaceFile.copyRegular"));
        #[cfg(any(windows, target_os = "linux"))]
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_DIRECTORY_RELOCATE_CAPABILITY
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceDirectory.relocateSelect"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceDirectory.relocateReview"
        ));
        assert!(mobile_request_allowed("mobile.workspaceDirectory.relocate"));
        #[cfg(any(windows, target_os = "linux"))]
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_DIRECTORY_COPY_CAPABILITY
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceDirectory.copySelect"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceDirectory.copyReview"
        ));
        assert!(mobile_request_allowed("mobile.workspaceDirectory.copy"));
        #[cfg(any(windows, target_os = "linux"))]
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_NATIVE_TRASH_CAPABILITY
        ));
        assert!(mobile_request_allowed("mobile.workspaceRecovery.review"));
        assert!(mobile_request_allowed("mobile.workspaceRecovery.trash"));
        assert!(mobile_request_allowed("mobile.workspaceRecovery.list"));
        assert!(mobile_request_allowed("mobile.workspaceRecovery.restore"));
        #[cfg(windows)]
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_CROSS_VOLUME_TRASH_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_TEXT_MOVE_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspaceFile.move"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_TEXT_TRASH_CAPABILITY));
        for request in [
            "mobile.workspaceFile.trash",
            "mobile.workspaceTrash.list",
            "mobile.workspaceTrash.restore",
        ] {
            assert!(mobile_request_allowed(request), "{request}");
        }
        assert!(MOBILE_HELLO_CAPABILITIES
            .contains(&RUNTIME_HOST_MOBILE_CODEX_WORKSPACE_FILES_CAPABILITY));
        assert!(
            MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_PROMPT_FILE_UPLOAD_CAPABILITY)
        );
        assert!(MOBILE_HELLO_CAPABILITIES
            .contains(&RUNTIME_HOST_MOBILE_PROMPT_ATTACHMENT_READ_CAPABILITY));
        for request in [
            "mobile.workspaceQuickOpen.start",
            "mobile.workspaceQuickOpen.search",
            "mobile.workspaceQuickOpen.stop",
            "mobile.workspaceContent.search",
            "mobile.workspaceFile.read",
            "mobile.workspaceFile.imagePreview",
            "mobile.promptFile.start",
            "mobile.promptFile.chunk",
            "mobile.promptFile.complete",
            "mobile.promptFile.cancel",
            "mobile.promptAttachment.read",
        ] {
            assert!(mobile_request_allowed(request), "{request}");
        }
    }

    #[test]
    fn mobile_content_search_advertises_read_only_route() {
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_CONTENT_SEARCH_CAPABILITY
        ));
        assert!(mobile_request_allowed("mobile.workspaceContent.search"));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_CONTENT_CURSOR_CAPABILITY
        ));
        for route in [
            "mobile.workspaceContent.start",
            "mobile.workspaceContent.next",
            "mobile.workspaceContent.cancel",
        ] {
            assert!(mobile_request_allowed(route), "{route}");
        }
    }

    #[test]
    fn mobile_filename_search_advertises_only_registered_routes() {
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_WORKSPACE_FILENAME_CURSOR_CAPABILITY
        ));
        for route in [
            "mobile.workspaceFilename.start",
            "mobile.workspaceFilename.next",
            "mobile.workspaceFilename.cancel",
        ] {
            assert!(mobile_request_allowed(route), "{route}");
        }
        assert!(!mobile_request_allowed("mobile.workspaceFilename.write"));
    }

    #[test]
    fn mobile_favorites_expose_only_registered_project_scoped_routes() {
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_GIT_FAVORITES_CAPABILITY));
        assert!(mobile_request_allowed("mobile.gitFavorites.get"));
        assert!(mobile_request_allowed("mobile.gitFavorites.compareAndSet"));
        assert!(MOBILE_HELLO_CAPABILITIES
            .contains(&RUNTIME_HOST_MOBILE_WORKSPACE_BRANCH_SWITCH_CAPABILITY));
        assert!(mobile_request_allowed("mobile.workspace.switchBranch"));
        assert!(mobile_request_allowed(
            "mobile.workspace.checkoutRemoteBranch"
        ));
        assert!(mobile_request_allowed(
            "mobile.workspaceGit.remoteCheckoutReview"
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_REMOTE_CHECKOUT_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_BRANCH_WORKTREE_CAPABILITY
        ));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(
            &crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_GIT_REMOTE_WORKTREE_CAPABILITY
        ));
        for local in [
            "gitFavorites.get",
            "gitFavorites.forWorkspace",
            "gitFavorites.forDirectory",
            "gitFavorites.compareAndSet",
            "gitFavorites.casForWorkspace",
            "gitFavorites.casForDirectory",
            "gitFavorites.seedClassic",
            "gitFavorites.seedNative",
            "workspace.switchBranch",
        ] {
            assert!(!mobile_request_allowed(local), "{local}");
        }
    }

    #[test]
    fn mobile_context_does_not_enable_private_history_routes() {
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_AGENT_CONTEXT_CAPABILITY));
        assert!(mobile_request_allowed("mobile.agentContext.get"));
        assert!(mobile_request_allowed("mobile.agentContext.summarize"));
        for verb in [
            "agentContext.get",
            "agentContext.summarize",
            "agentHistory.search",
            "agentHistory.messages",
            "agentHistory.locateExact",
            "agentHistory.resumeExact",
            "agentHistory.clear",
        ] {
            assert!(!mobile_request_allowed(verb), "{verb}");
        }
    }

    #[test]
    fn mobile_terminal_model_menu_uses_dedicated_routes() {
        for verb in [
            "mobile.terminalModel.get",
            "mobile.terminalModel.switch",
            "mobile.terminalModel.cancel",
        ] {
            assert!(mobile_request_allowed(verb), "{verb}");
        }
        for verb in [
            "terminalModel.get",
            "terminalModel.switch",
            "terminalModel.cancel",
        ] {
            assert!(!mobile_request_allowed(verb), "{verb}");
        }
    }

    #[test]
    fn mobile_tab_pin_and_interrupt_have_narrow_dedicated_routes() {
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_TAB_PIN_CAPABILITY));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_MOBILE_AGENT_INTERRUPT_CAPABILITY));
        assert!(mobile_request_allowed("mobile.tab.pin.cas"));
        assert!(mobile_request_allowed("mobile.agent.interruptVerified"));
        assert!(MOBILE_HELLO_CAPABILITIES
            .contains(&crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_AGENT_STEER_CAPABILITY));
        assert!(mobile_request_allowed("mobile.agent.steerVerified"));
        for verb in [
            "tab.pin.cas",
            "tab.upsert",
            "agent.interruptVerified",
            "agent.writeVerified",
            "agent.terminateVerified",
        ] {
            assert!(!mobile_request_allowed(verb), "{verb}");
        }
    }

    #[test]
    fn advertises_and_allows_speech_capabilities() {
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_AI_DICTATION_BACKENDS_CAPABILITY));
        assert!(MOBILE_HELLO_CAPABILITIES.contains(&RUNTIME_HOST_REMOTE_AI_DICTATION_CAPABILITY));
        assert!(mobile_request_allowed("mobile.aiDictation.capabilities"));
    }
}

#[cfg(test)]
mod relay_renewal_tests {
    #[test]
    fn disabling_renewal_preserves_all_other_mobile_capabilities() {
        let enabled = super::mobile_hello_capabilities(true);
        let disabled = super::mobile_hello_capabilities(false);
        assert!(enabled.contains(&"relayAuthorizationRenewalV1"));
        assert!(!disabled.contains(&"relayAuthorizationRenewalV1"));
        assert_eq!(enabled.len(), disabled.len() + 1);
    }
}
