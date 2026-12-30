use std::collections::BTreeMap;

use crate::terminal_host::host_error::{HostError, HostResult, OutcomeClass};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};

/// Wire protocol version. Must stay in lockstep with the Flutter client
/// (`aleraTerminalHostProtocolVersion`).
pub const PROTOCOL_VERSION: i64 = 4;
pub const ORCHESTRATION_PROTOCOL_VERSION: i64 = 2;
pub const DISPATCH_PREAMBLE_VERSION: i64 = 2;
pub const ORCHESTRATION_SKILL_VERSION: i64 = 3;
pub const ORCHESTRATION_ACCEPTANCE_TIMEOUT_MS: u64 = 90_000;
/// Longest wait the host will hold a parked orchestration request for. Shared
/// with the CLI so `--timeout-ms` can refuse a budget the host would silently
/// cut down to this.
pub const ORCHESTRATION_MAX_WAIT_TIMEOUT_MS: u64 = 600_000;
pub const RUNTIME_HOST_CAPABILITY: &str = "runtimeStore";
pub const RUNTIME_HOST_BOOTSTRAP_CAPABILITY: &str = "sshTargetBootstrap";
pub const RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY: &str = "managedWorkspaceLifecycle";
pub const RUNTIME_HOST_MOBILE_CAPABILITY: &str = "mobileCompanionAccess";
pub const RUNTIME_HOST_MOBILE_NETBIRD_CAPABILITY: &str = "mobileNetBirdGatewayV1";
pub const RUNTIME_HOST_WORKSPACE_SECTIONS_CAPABILITY: &str = "workspaceSectionsV1";
pub const RUNTIME_HOST_SHARED_SCRATCH_CAPABILITY: &str = "sharedScratchTabsV1";
// Advertised once mobile clients may call workspace mutations (pin, link,
// create/remove managed, tab removal). Mobile apps feature-check this instead
// of the negotiated mobile protocol version.
pub const RUNTIME_HOST_MOBILE_MUTATIONS_CAPABILITY: &str = "mobileWorkspaceMutations";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_ARCHIVE_CAPABILITY: &str = "mobileWorkspaceArchiveV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_BRANCH_SWITCH_CAPABILITY: &str = "mobileWorkspaceBranchSwitchV1";
pub const RUNTIME_HOST_MOBILE_SIDEBAR_PARITY_CAPABILITY: &str = "mobileWorkspaceSidebarParityV1";
pub const RUNTIME_HOST_MOBILE_PROJECT_MANAGEMENT_CAPABILITY: &str = "mobileProjectManagementV1";
pub const RUNTIME_HOST_MOBILE_TAB_RENAME_CAPABILITY: &str = "mobileTabRenameV1";
pub const RUNTIME_HOST_MOBILE_TERMINAL_TITLES_CAPABILITY: &str = "mobileTerminalTitlesV1";
/// This advertises the *wire contract*, not that cross-Workspace moves are
/// enabled: the Host accepts named mobile attach/detach/restart and enforces
/// original receipt + sole View token for transferred tab.remove.
pub const RUNTIME_HOST_TERMINAL_NAMED_VIEW_LEASE_CAPABILITY: &str = "terminalNamedViewLeaseV1";
/// Verified raw snapshot-prefix reuse for mobile terminal.attach.
pub const RUNTIME_HOST_MOBILE_TERMINAL_SNAPSHOT_PREFIX_CAPABILITY: &str = "mobileTerminalSnapshotPrefixV1";
/// Opt-in larger byte-exact prefix proof; legacy proofs retain their 4 MiB cap.
pub const RUNTIME_HOST_MOBILE_TERMINAL_LARGE_SNAPSHOT_PREFIX_CAPABILITY: &str = "mobileTerminalLargeSnapshotPrefixV1";
/// Exact bounded ranges of retained raw PTY bytes; not standalone VT state.
pub const RUNTIME_HOST_MOBILE_TERMINAL_HISTORY_PAGE_CAPABILITY: &str = "mobileTerminalHistoryPageV1";
/// Independently certified line-oriented snapshots. Complex VT falls back.
pub const RUNTIME_HOST_MOBILE_TERMINAL_LINE_CHECKPOINT_CAPABILITY: &str = "mobileTerminalLineCheckpointV1";
pub const RUNTIME_HOST_MOBILE_TERMINAL_PORTABLE_CHECKPOINT_CAPABILITY: &str = "mobileTerminalPortableCheckpointV1";
/// Attach/restart replies are ordered after covered output and before later PTY output.
/// Phones can use receipt of the response itself as the snapshot/live boundary.
pub const RUNTIME_HOST_MOBILE_TERMINAL_ORDERED_ATTACH_CAPABILITY: &str = "mobileTerminalOrderedAttachV1";
pub const RUNTIME_HOST_MOBILE_PORTABLE_SETTINGS_CAPABILITY: &str = "mobilePortableSettingsV1";
pub const RUNTIME_HOST_MOBILE_AGENT_QUOTA_CAPABILITY: &str = "mobileAgentQuotaV1";
/// The existing agentQuota.snapshot RPC accepts provider/accountId filters,
/// fetching one account without refreshing every configured provider.
pub const RUNTIME_HOST_MOBILE_AGENT_QUOTA_PARTIAL_REFRESH_CAPABILITY: &str =
    "agentQuotaPartialRefreshV1";
pub const RUNTIME_HOST_AGENT_QUOTA_CLAUDE_TUI_CAPABILITY: &str = "agentQuotaClaudeTuiV1";
pub const RUNTIME_HOST_CODEX_RESET_CREDITS_CAPABILITY: &str = "codexResetCreditsV1";
pub const RUNTIME_HOST_MOBILE_HOST_TOOLS_CAPABILITY: &str = "mobileHostToolsV1";
/// Advertised once authenticated mobile clients may stream prompt images into
/// the runtime-owned image store for New Workspace From Prompt.
pub const RUNTIME_HOST_MOBILE_PROMPT_IMAGE_UPLOAD_CAPABILITY: &str = "mobilePromptImageUploadV1";
/// A paired phone can search and read bounded workspace files and list saved
/// Codex prompts without receiving unrestricted host filesystem access.
pub const RUNTIME_HOST_MOBILE_CODEX_WORKSPACE_FILES_CAPABILITY: &str =
    "mobileCodexWorkspaceFilesV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_CONTENT_SEARCH_CAPABILITY: &str =
    "mobileWorkspaceContentSearchV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_CONTENT_CURSOR_CAPABILITY: &str =
    "mobileWorkspaceContentCursorV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_FILENAME_CURSOR_CAPABILITY: &str =
    "mobileWorkspaceFilenameCursorV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_FILENAME_REFRESH_CAPABILITY: &str =
    "mobileWorkspaceFilenameRefreshV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_WATCH_CAPABILITY: &str = "mobileWorkspaceWatchV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_CONTENT_OPTIONS_CAPABILITY: &str =
    "mobileWorkspaceContentOptionsV1";
/// Paired phones may read a bounded exact-path Git diff, without executing
/// arbitrary commands or sending workspace contents through a cloud server.
pub const RUNTIME_HOST_MOBILE_WORKSPACE_FILE_DIFF_CAPABILITY: &str = "mobileWorkspaceFileDiffV1";
pub const RUNTIME_HOST_MOBILE_GIT_DIFF_SNAPSHOT_CAPABILITY: &str = "mobileWorkspaceGitDiffSnapshotV1";
pub const RUNTIME_HOST_MOBILE_GIT_DIFF_DELTA_CAPABILITY: &str = "mobileWorkspaceGitDiffDeltaV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_GIT_STATUS_CAPABILITY: &str = "mobileWorkspaceGitStatusV1";
pub const RUNTIME_HOST_MOBILE_GIT_STATUS_PREVIEW_CAPABILITY: &str = "mobileWorkspaceGitStatusPreviewV1";
pub const RUNTIME_HOST_MOBILE_GIT_RECENT_PREVIEW_CAPABILITY: &str = "mobileWorkspaceGitRecentPreviewV1";
pub const RUNTIME_HOST_MOBILE_GIT_STATUS_BATCH_CAPABILITY: &str = "mobileWorkspaceGitStatusBatchV1";
pub const RUNTIME_HOST_MOBILE_GIT_LIST_DELTA_CAPABILITY: &str = "mobileWorkspaceGitListDeltaV1";
pub const RUNTIME_HOST_MOBILE_GIT_HISTORY_DELTA_CAPABILITY: &str = "mobileWorkspaceGitHistoryDeltaV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_READ_CAPABILITY: &str = "mobileWorkspaceGitScopeReadV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_LINKED_READ_CAPABILITY: &str = "mobileWorkspaceGitScopeLinkedReadV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_LINKED_COMMIT_CAPABILITY: &str = "mobileWorkspaceGitScopeLinkedCommitV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_LINKED_INDEX_CAPABILITY: &str = "mobileWorkspaceGitScopeLinkedIndexV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_GITLINK_CAPABILITY: &str = "mobileWorkspaceGitScopeGitlinkV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_GITLINK_UNSTAGE_CAPABILITY: &str = "mobileWorkspaceGitScopeGitlinkUnstageV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_SUBMODULE_CHECKOUT_CAPABILITY: &str = "mobileWorkspaceGitScopeSubmoduleCheckoutV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_WRITE_CAPABILITY: &str = "mobileWorkspaceGitScopeWriteV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_BRANCH_CAPABILITY: &str = "mobileWorkspaceGitScopeBranchV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_HISTORY_CAPABILITY: &str = "mobileWorkspaceGitScopeHistoryV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_FILE_HISTORY_CAPABILITY: &str = "mobileWorkspaceGitScopeFileHistoryV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_CAPABILITY: &str = "mobileWorkspaceGitScopeRemoteV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_SYNC_CAPABILITY: &str = "mobileWorkspaceGitScopeSyncV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_BRANCH_CAPABILITY: &str = "mobileWorkspaceGitScopeRemoteBranchV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_STASH_CAPABILITY: &str = "mobileWorkspaceGitScopeStashV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_STASH_BATCH_IGNORE_CAPABILITY: &str = "mobileWorkspaceGitScopeStashBatchIgnoreV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_TAG_CAPABILITY: &str = "mobileWorkspaceGitScopeTagV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_INTEGRATE_CAPABILITY: &str = "mobileWorkspaceGitScopeIntegrateV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_RECOVERY_CAPABILITY: &str = "mobileWorkspaceGitScopeRecoveryV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_REWRITE_CAPABILITY: &str = "mobileWorkspaceGitScopeRewriteV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_TAG_CAPABILITY: &str = "mobileWorkspaceGitScopeRemoteTagV1";
pub const RUNTIME_HOST_MOBILE_GIT_SCOPE_REMOTE_INTEGRATE_CAPABILITY: &str = "mobileWorkspaceGitScopeRemoteIntegrateV1";
pub const RUNTIME_HOST_MOBILE_DIRECTORY_BROWSE_CAPABILITY: &str =
    "mobileWorkspaceDirectoryBrowseV1";
pub const RUNTIME_HOST_MOBILE_DIRECTORY_VIEW_CAPABILITY: &str = "mobileWorkspaceDirectoryViewV1";
pub const RUNTIME_HOST_MOBILE_ENTRY_DETAILS_CAPABILITY: &str = "mobileWorkspaceEntryDetailsV1";
pub const RUNTIME_HOST_MOBILE_DESKTOP_NAVIGATION_CAPABILITY: &str = "mobileDesktopNavigationV1";
pub const RUNTIME_HOST_MOBILE_IMAGE_PREVIEW_CAPABILITY: &str = "mobileWorkspaceImagePreviewV1";
pub const RUNTIME_HOST_MOBILE_MEDIA_PREVIEW_CAPABILITY: &str = "mobileWorkspaceMediaPreviewV1";
pub const RUNTIME_HOST_MOBILE_TEXT_EDIT_CAPABILITY: &str = "mobileWorkspaceTextEditV1";
pub const RUNTIME_HOST_MOBILE_LANGUAGE_NAVIGATION_CAPABILITY: &str =
    "mobileWorkspaceLanguageNavigationV1";
pub const RUNTIME_HOST_MOBILE_COMMITTED_AI_REVIEW_PREPARE_CAPABILITY: &str =
    "mobileCommittedAiReviewPreparationV1";
pub const RUNTIME_HOST_MOBILE_COMMITTED_AI_REVIEW_CAPABILITY: &str =
    "mobileCommittedAiReviewV1";
pub const RUNTIME_HOST_MOBILE_WORKING_TREE_READING_DIFF_CAPABILITY: &str =
    "mobileWorkingTreeReadingDiffV1";
pub const RUNTIME_HOST_MOBILE_TEXT_CREATE_CAPABILITY: &str = "mobileWorkspaceTextCreateV1";
pub const RUNTIME_HOST_MOBILE_DIRECTORY_CREATE_CAPABILITY: &str = "mobileWorkspaceDirectoryCreateV1";
pub const RUNTIME_HOST_MOBILE_TEXT_RENAME_CAPABILITY: &str = "mobileWorkspaceTextRenameV1";
pub const RUNTIME_HOST_MOBILE_REGULAR_RENAME_CAPABILITY: &str = "mobileWorkspaceRegularRenameV1";
pub const RUNTIME_HOST_MOBILE_REGULAR_MOVE_CAPABILITY: &str = "mobileWorkspaceRegularMoveV1";
pub const RUNTIME_HOST_MOBILE_REGULAR_COPY_CAPABILITY: &str = "mobileWorkspaceRegularCopyV1";
#[cfg(any(windows, target_os = "linux"))]
pub const RUNTIME_HOST_MOBILE_DIRECTORY_RELOCATE_CAPABILITY: &str = "mobileWorkspaceDirectoryRelocateV1";
#[cfg(any(windows, target_os = "linux"))]
pub const RUNTIME_HOST_MOBILE_DIRECTORY_COPY_CAPABILITY: &str = "mobileWorkspaceDirectoryCopyV1";
#[cfg(any(windows, target_os = "linux"))]
pub const RUNTIME_HOST_MOBILE_NATIVE_TRASH_CAPABILITY: &str = "mobileWorkspaceNativeTrashV1";
#[cfg(windows)]
pub const RUNTIME_HOST_MOBILE_CROSS_VOLUME_TRASH_CAPABILITY: &str = "mobileWorkspaceCrossVolumeTrashV1";
pub const RUNTIME_HOST_MOBILE_TEXT_TRASH_CAPABILITY: &str = "mobileWorkspaceTextTrashV1";
pub const RUNTIME_HOST_MOBILE_TEXT_MOVE_CAPABILITY: &str = "mobileWorkspaceTextMoveV1";
pub const RUNTIME_HOST_MOBILE_GIT_STAGE_CAPABILITY: &str = "mobileWorkspaceGitStageV1";
pub const RUNTIME_HOST_MOBILE_GIT_PARTIAL_STAGE_CAPABILITY: &str = "mobileWorkspaceGitPartialStageV1";
pub const RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_CAPABILITY: &str = "mobileWorkspaceGitHostedReviewV1";
pub const RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_BINDING_CAPABILITY: &str = "mobileWorkspaceGitHostedReviewBindingV1";
pub const RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_CONTENT_CAPABILITY: &str = "mobileWorkspaceGitHostedReviewContentV1";
pub const RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_COMMENT_CAPABILITY: &str = "mobileWorkspaceGitHostedReviewCommentV1";
pub const RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_TASK_CAPABILITY: &str = "mobileWorkspaceGitHostedReviewTaskV1";
pub const RUNTIME_HOST_MOBILE_GIT_HOSTED_REVIEW_PAGING_CAPABILITY: &str = "mobileWorkspaceGitHostedReviewPagingV1";
pub const RUNTIME_HOST_MOBILE_GIT_RETAINED_REVIEW_DIFF_CAPABILITY: &str = "mobileWorkspaceGitRetainedReviewDiffV1";
pub const RUNTIME_HOST_MOBILE_GIT_OPEN_HOSTED_REVIEW_DIFF_CAPABILITY: &str = "mobileWorkspaceGitOpenHostedReviewDiffV1";
pub const RUNTIME_HOST_MOBILE_GIT_COMMIT_CAPABILITY: &str = "mobileWorkspaceGitCommitV1";
pub const RUNTIME_HOST_MOBILE_GIT_SYNC_CAPABILITY: &str = "mobileWorkspaceGitSyncV1";
pub const RUNTIME_HOST_MOBILE_GIT_BATCH_CAPABILITY: &str = "mobileWorkspaceGitBatchV1";
pub const RUNTIME_HOST_MOBILE_GIT_STASH_CAPABILITY: &str = "mobileWorkspaceGitStashV1";
pub const RUNTIME_HOST_MOBILE_GIT_STASH_PREVIEW_CAPABILITY: &str = "mobileWorkspaceGitStashPreviewV1";
pub const RUNTIME_HOST_MOBILE_GIT_STASH_MANAGE_CAPABILITY: &str = "mobileWorkspaceGitStashManageV1";
pub const RUNTIME_HOST_MOBILE_GIT_BRANCH_MANAGE_CAPABILITY: &str = "mobileWorkspaceGitBranchManageV1";
pub const RUNTIME_HOST_MOBILE_GIT_BRANCH_REMOTE_CAPABILITY: &str = "mobileWorkspaceGitBranchRemoteV1";
pub const RUNTIME_HOST_MOBILE_GIT_REMOTE_CHECKOUT_CAPABILITY: &str = "mobileWorkspaceGitRemoteCheckoutV1";
pub const RUNTIME_HOST_MOBILE_GIT_BRANCH_WORKTREE_CAPABILITY: &str = "mobileWorkspaceGitBranchWorktreeV1";
pub const RUNTIME_HOST_MOBILE_GIT_REMOTE_WORKTREE_CAPABILITY: &str = "mobileWorkspaceGitRemoteWorktreeV1";
pub const RUNTIME_HOST_MOBILE_GIT_CHECKOUT_CAPABILITY: &str = "mobileWorkspaceGitCheckoutV1";
pub const RUNTIME_HOST_MOBILE_GIT_INTEGRATE_CAPABILITY: &str = "mobileWorkspaceGitIntegrateV1";
pub const RUNTIME_HOST_MOBILE_GIT_COMMIT_ACTIONS_CAPABILITY: &str = "mobileWorkspaceGitCommitActionsV1";
pub const RUNTIME_HOST_MOBILE_GIT_HISTORY_MUTATE_CAPABILITY: &str = "mobileWorkspaceGitHistoryMutateV1";
pub const RUNTIME_HOST_MOBILE_GIT_TAG_HISTORY_CAPABILITY: &str = "mobileWorkspaceGitTagHistoryV1";
pub const RUNTIME_HOST_MOBILE_GIT_FILE_HISTORY_CAPABILITY: &str = "mobileWorkspaceGitFileHistoryV1";
pub const RUNTIME_HOST_MOBILE_GIT_FILE_COMPARE_CAPABILITY: &str = "mobileWorkspaceGitFileCompareV1";
pub const RUNTIME_HOST_MOBILE_GIT_FILE_LATEST_CAPABILITY: &str = "mobileWorkspaceGitFileLatestV1";
pub const RUNTIME_HOST_MOBILE_GIT_BLAME_CAPABILITY: &str = "mobileWorkspaceGitBlameV1";
pub const RUNTIME_HOST_MOBILE_GIT_ARCHIVE_CAPABILITY: &str = "mobileWorkspaceGitArchiveV1";
pub const RUNTIME_HOST_MOBILE_GIT_DISCARD_CAPABILITY: &str = "mobileWorkspaceGitDiscardV1";
pub const RUNTIME_HOST_MOBILE_GIT_IGNORE_CAPABILITY: &str = "mobileWorkspaceGitIgnoreV1";
pub const RUNTIME_HOST_MOBILE_GIT_HISTORY_CAPABILITY: &str = "mobileWorkspaceGitHistoryV1";
pub const RUNTIME_HOST_MOBILE_GIT_BRANCH_HISTORY_CAPABILITY: &str =
    "mobileWorkspaceGitBranchHistoryV1";
pub const RUNTIME_HOST_MOBILE_GIT_HISTORY_PAGING_CAPABILITY: &str =
    "mobileWorkspaceGitHistoryPagingV1";
pub const RUNTIME_HOST_MOBILE_GIT_SAVED_BRANCH_HISTORY_CAPABILITY: &str =
    "mobileWorkspaceGitSavedBranchHistoryV1";
pub const RUNTIME_HOST_MOBILE_GIT_SAVED_BRANCH_REFRESH_CAPABILITY: &str =
    "mobileWorkspaceGitSavedBranchRefreshV1";
pub const RUNTIME_HOST_MOBILE_GIT_COMPARE_CAPABILITY: &str = "mobileWorkspaceGitCompareV1";
pub const RUNTIME_HOST_MOBILE_GIT_FULL_CONTEXT_CAPABILITY: &str = "mobileWorkspaceGitFullContextV1";
pub const RUNTIME_HOST_MOBILE_GIT_DIFF_AREA_CAPABILITY: &str = "mobileWorkspaceGitDiffAreaV1";
pub const RUNTIME_HOST_MOBILE_GIT_FAVORITES_CAPABILITY: &str = "mobileProjectGitFavoritesV1";
pub const RUNTIME_HOST_MOBILE_TAB_PIN_CAPABILITY: &str = "mobileTabPinV1";
pub const RUNTIME_HOST_MOBILE_AGENT_INTERRUPT_CAPABILITY: &str = "mobileAgentInterruptV1";
pub const RUNTIME_HOST_MOBILE_AGENT_STEER_CAPABILITY: &str = "mobileAgentSteerV1";
pub const RUNTIME_HOST_MOBILE_AGENT_CONTEXT_CAPABILITY: &str = "mobileAgentContextV1";
pub const RUNTIME_HOST_MOBILE_AGENT_HISTORY_CAPABILITY: &str = "mobileAgentHistoryV1";
pub const RUNTIME_HOST_MOBILE_AGENT_HISTORY_GLOBAL_CAPABILITY: &str = "mobileAgentHistoryGlobalV1";
pub const RUNTIME_HOST_MOBILE_AGENT_HISTORY_RECOVERY_CAPABILITY: &str = "mobileAgentHistoryRecoveryV1";
/// Retained name. Codex chat sessions are gone; older phones still feature-detect this string.
#[allow(dead_code)]
pub const RUNTIME_HOST_MOBILE_CODEX_SESSIONS_CAPABILITY: &str = "mobileCodexSessionsV1";
/// A paired phone can upload bounded general files into the runtime-owned
/// prompt attachment store using the same offset-checked chunking as images.
pub const RUNTIME_HOST_MOBILE_PROMPT_FILE_UPLOAD_CAPABILITY: &str = "mobilePromptFileUploadV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_UPLOAD_CAPABILITY: &str = "mobileWorkspaceUploadV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_ZIP_CAPABILITY: &str = "mobileWorkspaceZipV1";
pub const RUNTIME_HOST_MOBILE_WORKSPACE_ZIP_CREATE_CAPABILITY: &str = "mobileWorkspaceZipCreateV1";
pub const RUNTIME_HOST_MOBILE_PROMPT_ATTACHMENT_READ_CAPABILITY: &str =
    "mobilePromptAttachmentReadV1";
pub const RUNTIME_HOST_AI_DICTATION_CAPABILITY: &str = "aiDictationV1";
pub const RUNTIME_HOST_AI_DICTATION_MODELS_CAPABILITY: &str = "aiDictationModelsV2";
pub const RUNTIME_HOST_AI_DICTATION_BACKENDS_CAPABILITY: &str = "aiDictationBackendsV3";
/// Desktop account management backed by the Alera cloud identity service.
/// Account verbs remain unavailable to paired mobile clients.
pub const RUNTIME_HOST_ACCOUNT_CAPABILITY: &str = "aleraAccountV1";
/// The lead and group chat settings can be synchronized with the account.
pub const RUNTIME_HOST_LEAD_SETTINGS_SYNC_CAPABILITY: &str = "leadSettingsSyncV1";
/// The name a user gave to a tab can be given up again, also from a phone.
pub const RUNTIME_HOST_AUTOMATIC_TAB_TITLE_CAPABILITY: &str = "automaticTabTitleV1";
/// A paired phone may exchange its authenticated runtime connection for a
/// short-lived cloud enrollment code without learning the runtime credential.
pub const RUNTIME_HOST_MOBILE_CLOUD_ENROLLMENT_CAPABILITY: &str = "mobileCloudEnrollmentV1";
/// The runtime can deliver idempotent attention, done, and terminal-exit
/// events to account-owned mobile subscriptions.
pub const RUNTIME_HOST_CLOUD_PUSH_CAPABILITY: &str = "cloudPushNotificationsV1";
// Advertised additively: older hosts stay usable for non-orchestration verbs,
// so clients must feature-check this capability instead of the protocol version.
pub const RUNTIME_HOST_ORCHESTRATION_CAPABILITY: &str = "orchestration";
pub const RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY: &str =
    "orchestrationTerminalInspectionV1";
pub const RUNTIME_HOST_ORCHESTRATION_WAIT_CAPABILITY: &str = "orchestrationWaitV1";
// Advertised once dispatch honors the explicit agent adapter override. Older
// hosts ignore assumeAgent, so callers must negotiate this capability first.
pub const RUNTIME_HOST_ORCHESTRATION_ASSUME_AGENT_CAPABILITY: &str = "orchestrationAssumeAgentV1";
// Advertised once the host stores the user-declared agent profile catalog.
// Purely additive: older hosts simply do not answer agentProfile.* verbs, so
// callers negotiate this instead of comparing protocol versions.
pub const RUNTIME_HOST_AGENT_PROFILES_CAPABILITY: &str = "orchestrationAgentProfilesV1";
// Advertised once the host persists the user-defined order of agent profiles.
// This is additive so a newer app can remain attached to an older host.
pub const RUNTIME_HOST_AGENT_PROFILE_ORDERING_CAPABILITY: &str =
    "orchestrationAgentProfileOrderingV1";
// Advertised once agent profiles may carry validated, adapter-specific launch
// configuration. This is additive so a new app can fall back to Command when
// attached to an older live host.
pub const RUNTIME_HOST_MANAGED_AGENT_PROFILES_CAPABILITY: &str =
    "orchestrationManagedAgentProfilesV1";
pub const RUNTIME_HOST_AGENT_PROFILE_PROMPT_LAUNCH_CAPABILITY: &str = "agentProfilePromptLaunchV1";
// Advertised once runs carry a user-approved execution policy. A run without a
// policy schedules exactly as before, so this stays a feature check.
pub const RUNTIME_HOST_RUN_POLICY_CAPABILITY: &str = "orchestrationRunPolicyV1";
// Advertised once terminal.write supports host-sequenced bracketed paste and
// deferred Enter. Older hosts ignore those fields, so CLI callers must require
// this capability before relying on --enter or --submit.
pub const RUNTIME_HOST_TERMINAL_DEFERRED_INPUT_CAPABILITY: &str = "terminalDeferredInputV1";
// Advertised once the host tracks terminal viewport drivers (mobile presence
// lock): `terminalDriverChanged` events, `terminal.reclaim`, and
// `terminal.driver.list`.
pub const RUNTIME_HOST_TERMINAL_DRIVER_CAPABILITY: &str = "terminalDriverPresence";
// Advertised once callers can explicitly replace a terminal process while
// preserving its handle and scrollback. Older hosts remain attachable.
pub const RUNTIME_HOST_TERMINAL_RESTART_CAPABILITY: &str = "terminalRestartV1";
pub const RUNTIME_HOST_TERMINAL_PULSE_CAPABILITY: &str = "terminalPulseV1";
/// The client may ask, in its `hello`, to switch this connection to
/// length-prefixed binary frames. Negotiated per client, so an older app and
/// the `alera` CLI keep getting newline-delimited JSON from the same host.
pub const RUNTIME_HOST_BINARY_FRAMES_CAPABILITY: &str = "binaryFrames";
/// Last line before the connection switches to frames. Everything after it is
/// framed, so a reader can flip on seeing it without any out-of-band signal.
pub const BINARY_FRAMES_ENABLED_EVENT: &str = "binaryFramesEnabled";
pub const RUNTIME_HOST_LIFECYCLE_CAPABILITY: &str = "runtimeHostLifecycleV1";
/// The host can replace its own sidecar process through `host.restart`.
///
/// This is separate from the older lifecycle capability because older hosts
/// advertise that capability but only implement shutdown.
pub const RUNTIME_HOST_RESTART_CAPABILITY: &str = "runtimeHostRestartV1";
// Advertised once the host samples per-session CPU and memory and answers
// `resources.snapshot`. Additive: older hosts simply do not offer the verb, so
// clients feature-check this instead of the protocol version.
pub const RUNTIME_HOST_RESOURCE_MONITOR_CAPABILITY: &str = "resourceMonitorV1";
/// The host records the workers of Bots and answers `managementAgent.botWork`.
pub const RUNTIME_HOST_BOT_WORK_CAPABILITY: &str = "botWorkV1";
/// The host has a group chat for each project and answers `managementAgent.rooms`.
pub const RUNTIME_HOST_ROOMS_CAPABILITY: &str = "roomsV1";
/// The host keeps the last finished turn of each Agent and answers `agentActivity.list`.
pub const RUNTIME_HOST_AGENT_ACTIVITY_CAPABILITY: &str = "agentActivityV1";
/// The host itself refuses to remove a worktree with uncommitted files and
/// keeps the branch, so a client needs no check of its own.
pub const RUNTIME_HOST_WORKSPACE_REMOVAL_REQUIRES_CLEAN_CAPABILITY: &str =
    "workspaceRemovalRequiresCleanV1";
/// The host deletes the local branch too when `removeBranch` asks for it, and
/// refuses with `workspaceBranchNotMerged` until an unmerged one is confirmed.
pub const RUNTIME_HOST_WORKSPACE_REMOVAL_BRANCH_CHOICE_CAPABILITY: &str =
    "workspaceRemovalBranchChoiceV1";
/// A paired phone may read and mark the same list.
pub const RUNTIME_HOST_MOBILE_AGENT_ACTIVITY_CAPABILITY: &str = "mobileAgentActivityV1";
/// A paired phone may ask what the group chat has to tell the user, and hears
/// when there is more.
pub const RUNTIME_HOST_MOBILE_ROOM_NOTICES_CAPABILITY: &str = "mobileRoomNoticesV1";
/// A paired phone or browser hears `managementAccessChanged` when what it may do
/// with Bots changed, so it need not ask every few seconds.
pub const RUNTIME_HOST_MOBILE_MANAGEMENT_ACCESS_EVENTS_CAPABILITY: &str =
    "mobileManagementAccessEventsV1";
pub const RUNTIME_HOST_AGENT_STATUS_CAPABILITY: &str = "runtimeAgentStatusV1";
// Advertised once the host writes a rotated log file and reports its directory
// through `status.get`, so the desktop can collect runtime logs into a
// diagnostics bundle. Additive: a host without it simply reports no directory,
// so clients feature-check this instead of comparing protocol versions.
pub const RUNTIME_HOST_DIAGNOSTICS_LOGS_CAPABILITY: &str = "hostDiagnosticsLogsV1";
// Advertised once the host answers `shellEnvironment.reload`: re-probing the
// user's login shell so a tool installed mid-session resolves without a host
// restart. Additive, so clients feature-check this instead of the protocol
// version; a host that lacks it is still fully usable.
pub const RUNTIME_HOST_SHELL_ENVIRONMENT_RELOAD_CAPABILITY: &str = "shellEnvironmentReloadV1";
pub const RUNTIME_HOST_AUTOMATIONS_CAPABILITY: &str = "automationsV1";
// Retained for the later packaging/resolver phase (sidecar discovery).
#[allow(dead_code)]
pub const CLI_EXECUTABLE_NAME: &str = "alera";
#[allow(dead_code)]
pub const CLI_WINDOWS_EXECUTABLE_NAME: &str = "alera.exe";
pub const TERMINAL_HOST_COMMAND: &str = "terminal-host";

pub const DEFAULT_EMPTY_SHUTDOWN_DELAY_SECONDS: u64 = 30;
pub const DEFAULT_DETACHED_SESSION_SHUTDOWN_DELAY_SECONDS: u64 = 60 * 60;
pub const DEFAULT_SCROLLBACK_BYTES: u64 = 10 * 1000 * 1000;

/// Interactive shells start as login shells on macOS, where GUI apps inherit a
/// minimal `launchd` PATH and `~/.zprofile` is the usual place PATH is set up.
pub const fn default_login_shell() -> bool {
    cfg!(target_os = "macos")
}

/// Host-side lifecycle and retention configuration. Mirrors `TerminalHostConfig`.
#[derive(Debug, Clone, Copy)]
pub struct TerminalHostConfig {
    pub empty_shutdown_delay_seconds: u64,
    pub detached_session_shutdown_delay_seconds: u64,
    pub scrollback_bytes: u64,
    /// Cap on what an attach or a resynchronising snapshot replays into a
    /// client's emulator. Distinct from `scrollback_bytes`, which is what the
    /// host *retains* so `terminal.read` and checkpoints can page back through
    /// it; replaying all of that costs a VT parse per byte for history the
    /// emulator immediately drops.
    pub restore_snapshot_bytes: u64,
    pub persistent: bool,
    pub login_shell: bool,
}

impl Default for TerminalHostConfig {
    fn default() -> Self {
        TerminalHostConfig {
            empty_shutdown_delay_seconds: DEFAULT_EMPTY_SHUTDOWN_DELAY_SECONDS,
            detached_session_shutdown_delay_seconds:
                DEFAULT_DETACHED_SESSION_SHUTDOWN_DELAY_SECONDS,
            scrollback_bytes: DEFAULT_SCROLLBACK_BYTES,
            restore_snapshot_bytes: DEFAULT_SCROLLBACK_BYTES,
            persistent: false,
            login_shell: default_login_shell(),
        }
    }
}

impl TerminalHostConfig {
    /// Parse a `configure` payload, matching `TerminalHostConfig.fromJson`
    /// (every field must be a positive integer).
    pub fn from_json(value: &Value) -> HostResult<Self> {
        let scrollback_bytes = positive_int(value.get("scrollbackBytes"), "scrollbackBytes")?;
        Ok(TerminalHostConfig {
            empty_shutdown_delay_seconds: positive_int(
                value.get("emptyShutdownDelaySeconds"),
                "emptyShutdownDelaySeconds",
            )?,
            detached_session_shutdown_delay_seconds: positive_int(
                value.get("detachedSessionShutdownDelaySeconds"),
                "detachedSessionShutdownDelaySeconds",
            )?,
            scrollback_bytes,
            // An app that predates snapshot trimming sends no cap, and must
            // keep getting the whole buffer.
            restore_snapshot_bytes: value
                .get("restoreSnapshotBytes")
                .and_then(Value::as_u64)
                .filter(|bytes| *bytes > 0)
                .unwrap_or(scrollback_bytes),
            persistent: false,
            login_shell: value
                .get("loginShell")
                .and_then(Value::as_bool)
                .unwrap_or_else(default_login_shell),
        })
    }

    // Used by tests and kept as the symmetric counterpart of `from_json`.
    #[allow(dead_code)]
    pub fn to_json(self) -> Value {
        json!({
            "emptyShutdownDelaySeconds": self.empty_shutdown_delay_seconds,
            "detachedSessionShutdownDelaySeconds": self.detached_session_shutdown_delay_seconds,
            "scrollbackBytes": self.scrollback_bytes,
            "restoreSnapshotBytes": self.restore_snapshot_bytes,
            "persistent": self.persistent,
            "loginShell": self.login_shell,
        })
    }
}

/// A shell launch request, mirroring `TerminalHostLaunch`.
#[derive(Debug, Clone)]
pub struct TerminalHostLaunch {
    // Carried through the protocol for display parity; the host does not use
    // the label when spawning.
    #[allow(dead_code)]
    pub label: String,
    pub shell: String,
    pub arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
}

impl TerminalHostLaunch {
    pub fn from_json(value: &Value) -> HostResult<Self> {
        let shell = match value.get("shell") {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            _ => {
                return Err(HostError::format("Terminal host launch shell is required."));
            }
        };
        let label = match value.get("label") {
            Some(Value::String(s)) => s.clone(),
            _ => "shell".to_string(),
        };
        Ok(TerminalHostLaunch {
            label,
            shell,
            arguments: as_string_list(value.get("arguments")),
            environment: as_string_map(value.get("environment")),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "label": self.label,
            "shell": self.shell,
            "arguments": self.arguments,
            "environment": self.environment,
        })
    }
}

/// Standard base64 encoding, matching Dart's `base64Encode`.
pub fn encode_bytes(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// Encode a logical byte stream in two slices, without materializing the
/// joined input. Only the final block may carry base64 padding.
pub(super) fn encode_byte_slices(first: &[u8], second: &[u8]) -> String {
    encode_three_byte_slices(&[], first, second)
}

/// Encode a logical byte stream across up to three slices without materializing
/// a joined buffer. Only the final block carries base64 padding.
pub(super) fn encode_three_byte_slices(first: &[u8], second: &[u8], third: &[u8]) -> String {
    let slices = [first, second, third];
    let len = slices
        .iter()
        .try_fold(0usize, |acc, slice| acc.checked_add(slice.len()))
        .expect("byte length overflow");
    if len == 0 {
        return String::new();
    }
    let encoded_len = base64::encoded_len(len, true).expect("base64 length overflow");
    let mut output = vec![0; encoded_len];
    let mut written = 0usize;
    let mut carry = [0u8; 3];
    let mut carry_len = 0usize;

    for mut slice in slices {
        if slice.is_empty() {
            continue;
        }
        if carry_len > 0 {
            let take = (3 - carry_len).min(slice.len());
            carry[carry_len..carry_len + take].copy_from_slice(&slice[..take]);
            carry_len += take;
            slice = &slice[take..];
            if carry_len == 3 {
                written += STANDARD
                    .encode_slice(&carry, &mut output[written..])
                    .expect("exact base64 capacity");
                carry_len = 0;
            }
        }
        let full = slice.len() / 3 * 3;
        if full > 0 {
            written += STANDARD
                .encode_slice(&slice[..full], &mut output[written..])
                .expect("exact base64 capacity");
        }
        let rem = &slice[full..];
        if !rem.is_empty() {
            carry[..rem.len()].copy_from_slice(rem);
            carry_len = rem.len();
        }
    }
    if carry_len > 0 {
        written += STANDARD
            .encode_slice(&carry[..carry_len], &mut output[written..])
            .expect("exact base64 capacity");
    }
    debug_assert_eq!(written, encoded_len);
    String::from_utf8(output).expect("base64 is ASCII")
}

/// Decode a base64 string field, matching `decodeTerminalHostBytes`: a missing,
/// non-string, or empty value yields no bytes; an invalid string is an error.
pub fn decode_bytes(value: Option<&Value>) -> HostResult<Vec<u8>> {
    match value {
        Some(Value::String(s)) if !s.is_empty() => STANDARD
            .decode(s)
            .map_err(|error| HostError::format(error.to_string())),
        _ => Ok(Vec::new()),
    }
}

/// Coerce a JSON value into a list of strings, dropping non-string items,
/// matching `asTerminalHostStringList`.
pub fn as_string_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

/// Coerce a JSON value into a string map, dropping non-string entries, matching
/// `asTerminalHostStringMap`.
pub fn as_string_map(value: Option<&Value>) -> BTreeMap<String, String> {
    match value {
        Some(Value::Object(map)) => map
            .iter()
            .filter_map(|(key, val)| val.as_str().map(|v| (key.clone(), v.to_string())))
            .collect(),
        _ => BTreeMap::new(),
    }
}

/// Require a JSON object, matching `asTerminalHostMap`. A missing value is
/// treated as an empty object, matching the Dart call sites that default the
/// payload to `{}`.
pub fn require_object<'a>(
    value: Option<&'a Value>,
    label: &str,
) -> HostResult<&'a Map<String, Value>> {
    match value {
        Some(Value::Object(map)) => Ok(map),
        None | Some(Value::Null) => {
            Err(HostError::format(format!("{label} must be a JSON object.")))
        }
        Some(_) => Err(HostError::format(format!("{label} must be a JSON object."))),
    }
}

/// Read an `int?` field defaulting to `fallback`, matching the
/// `(payload['x'] as int?) ?? fallback` pattern used for cols/rows.
pub fn int_or(value: &Value, key: &str, fallback: i64) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(fallback)
}

fn positive_int(value: Option<&Value>, label: &str) -> HostResult<u64> {
    match value.and_then(Value::as_i64) {
        Some(v) if v > 0 => Ok(v as u64),
        _ => Err(HostError::format(format!(
            "{label} must be a positive integer."
        ))),
    }
}

/// Build a success response frame `{id, ok: true, payload}`.
pub fn ok_response(id: i64, payload: Value) -> Value {
    trace_response_outcome(id, OutcomeClass::Ok, None);
    // Move the owned payload into its envelope. json! serializes borrowed
    // expressions into fresh Values, including multi-megabyte snapshots.
    Value::Object(Map::from_iter([
        ("id".into(), Value::from(id)),
        ("ok".into(), Value::Bool(true)),
        ("payload".into(), payload),
    ]))
}

/// Build an error response frame `{id, ok: false, error}`.
pub fn error_response(id: i64, error: &HostError) -> Value {
    let response = error.wire_response(id);
    trace_response_outcome(id, error.outcome_class(), error.error_code());
    response
}

fn trace_response_outcome(id: i64, outcome_class: OutcomeClass, error_code: Option<&str>) {
    tracing::debug!(
        id = id,
        outcome_class = outcome_class.as_str(),
        error_code = error_code.unwrap_or(""),
        "terminal host response built"
    );
}

/// Build an event frame `{event, payload}`.
pub fn event(name: &str, payload: Value) -> Value {
    Value::Object(Map::from_iter([
        ("event".into(), Value::from(name)),
        ("payload".into(), payload),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips() {
        let config = TerminalHostConfig {
            empty_shutdown_delay_seconds: 5,
            detached_session_shutdown_delay_seconds: 6,
            scrollback_bytes: 7,
            restore_snapshot_bytes: 4,
            persistent: false,
            login_shell: !default_login_shell(),
        };
        let parsed = TerminalHostConfig::from_json(&config.to_json()).unwrap();
        assert_eq!(parsed.empty_shutdown_delay_seconds, 5);
        assert_eq!(parsed.detached_session_shutdown_delay_seconds, 6);
        assert_eq!(parsed.scrollback_bytes, 7);
        assert_eq!(parsed.restore_snapshot_bytes, 4);
        assert_eq!(parsed.login_shell, !default_login_shell());
    }

    #[test]
    fn config_without_a_restore_cap_replays_the_whole_buffer() {
        // An app that predates snapshot trimming sends no cap.
        let parsed = TerminalHostConfig::from_json(&json!({
            "emptyShutdownDelaySeconds": 5,
            "detachedSessionShutdownDelaySeconds": 6,
            "scrollbackBytes": 7,
        }))
        .unwrap();

        assert_eq!(parsed.restore_snapshot_bytes, 7);
    }

    #[test]
    fn config_without_login_shell_key_uses_the_platform_default() {
        let parsed = TerminalHostConfig::from_json(&json!({
            "emptyShutdownDelaySeconds": 5,
            "detachedSessionShutdownDelaySeconds": 6,
            "scrollbackBytes": 7,
        }))
        .unwrap();

        assert_eq!(parsed.login_shell, default_login_shell());
        assert_eq!(parsed.login_shell, cfg!(target_os = "macos"));
    }

    #[test]
    fn config_rejects_non_positive() {
        let value = json!({
            "emptyShutdownDelaySeconds": 0,
            "detachedSessionShutdownDelaySeconds": 6,
            "scrollbackBytes": 7,
        });
        let error = TerminalHostConfig::from_json(&value).unwrap_err();
        assert_eq!(
            error.wire_message(),
            "FormatException: emptyShutdownDelaySeconds must be a positive integer."
        );
    }

    #[test]
    fn launch_requires_shell() {
        let error = TerminalHostLaunch::from_json(&json!({"label": "x"})).unwrap_err();
        assert_eq!(
            error.wire_message(),
            "FormatException: Terminal host launch shell is required."
        );
    }

    #[test]
    fn launch_coerces_collections() {
        let launch = TerminalHostLaunch::from_json(&json!({
            "shell": "/bin/zsh",
            "arguments": ["-l", 42, "-i"],
            "environment": {"A": "1", "B": 2, "C": "3"},
        }))
        .unwrap();
        assert_eq!(launch.label, "shell");
        assert_eq!(launch.arguments, vec!["-l".to_string(), "-i".to_string()]);
        assert_eq!(launch.environment.get("A").map(String::as_str), Some("1"));
        assert_eq!(launch.environment.get("C").map(String::as_str), Some("3"));
        assert!(!launch.environment.contains_key("B"));
    }

    /// Diagnostics logging is advertised as a capability, never as a protocol
    /// bump: a version mismatch makes the app treat a live host as unusable, so
    /// an additive feature that raised the version would break every client
    /// that is still on the previous build.
    #[test]
    fn diagnostics_logging_stayed_additive() {
        assert_eq!(PROTOCOL_VERSION, 4);
        assert_eq!(
            RUNTIME_HOST_DIAGNOSTICS_LOGS_CAPABILITY,
            "hostDiagnosticsLogsV1"
        );
    }

    #[test]
    fn split_base64_matches_contiguous_encoding_at_every_padding_boundary() {
        let data: Vec<u8> = (0..257).map(|n| (n * 29 % 256) as u8).collect();
        for len in 0..=data.len() {
            let expected = encode_bytes(&data[..len]);
            for split in 0..=len {
                assert_eq!(
                    encode_byte_slices(&data[..split], &data[split..len]),
                    expected
                );
            }
        }
    }

    #[test]
    fn bytes_round_trip() {
        let encoded = encode_bytes(b"hello");
        let decoded = decode_bytes(Some(&Value::String(encoded))).unwrap();
        assert_eq!(decoded, b"hello");
        assert!(decode_bytes(None).unwrap().is_empty());
        assert!(
            decode_bytes(Some(&Value::String(String::new())))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn response_and_event_move_owned_large_payloads_without_cloning() {
        let snapshot = "a".repeat(1024 * 1024);
        let pointer = snapshot.as_ptr();
        let payload = Value::Object(Map::from_iter([(
            "snapshotBase64".into(),
            Value::String(snapshot),
        )]));
        let wrapped = ok_response(7, payload);
        assert_eq!(wrapped["id"], 7);
        assert_eq!(wrapped["ok"], true);
        assert_eq!(
            wrapped["payload"]["snapshotBase64"]
                .as_str()
                .unwrap()
                .as_ptr(),
            pointer
        );

        let snapshot = "b".repeat(1024 * 1024);
        let pointer = snapshot.as_ptr();
        let wrapped = event("restore", Value::String(snapshot));
        assert_eq!(wrapped["event"], "restore");
        assert_eq!(wrapped["payload"].as_str().unwrap().as_ptr(), pointer);
    }

    #[test]
    fn response_outcome_tracing_does_not_change_wire_shape() {
        assert_eq!(
            ok_response(1, json!({"value": true})),
            json!({"id": 1, "ok": true, "payload": {"value": true}})
        );

        let error = HostError::conflict(
            "workspace_revision_conflict",
            "refresh and retry",
            json!({"expected": 1}),
        );
        assert_eq!(
            error_response(2, &error),
            json!({
                "id": 2,
                "ok": false,
                "error": "refresh and retry",
                "errorCode": "workspace_revision_conflict",
                "errorDetails": {"expected": 1},
            })
        );
    }
}
