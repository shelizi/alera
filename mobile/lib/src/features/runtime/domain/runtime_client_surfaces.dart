import 'package:alera_mobile/src/features/runtime/domain/workspace_branch_removal.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_section_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_raw_terminal_history_page.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_context.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_creation_result.dart';
import 'package:alera_mobile/src/features/runtime/domain/prompt_image_upload.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_read_only_branches.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';

/// Capability advertised by runtimes whose mobile gateway accepts workspace
/// mutations (pin, link/unlink, create/remove managed, tab removal).
const String mobileWorkspaceMutationsCapability = 'mobileWorkspaceMutations';
const String mobileWorkspaceArchiveCapability = 'mobileWorkspaceArchiveV1';
const String mobileWorkspaceBranchSwitchCapability =
    'mobileWorkspaceBranchSwitchV1';

/// Optional read-only first paint. An index preview is never a full status
/// receipt and must not authorize writes or populate the complete-list cache.
const String mobileWorkspaceGitStatusPreviewCapability =
    'mobileWorkspaceGitStatusPreviewV1';
const String mobileWorkspaceGitRecentPreviewCapability =
    'mobileWorkspaceGitRecentPreviewV1';
const String mobileWorkspaceGitStatusBatchCapability =
    'mobileWorkspaceGitStatusBatchV1';

abstract interface class MobileWorkspaceGitStatusPreviewClient {
  bool get supportsWorkspaceGitStatusPreview;
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatusPreview(
    String workspaceId,
  );
}

abstract interface class MobileWorkspaceBranchSwitchClient {
  bool get supportsWorkspaceBranchSwitch;
  Future<WorkspaceSummary> switchWorkspaceBranch(
    WorkspaceSummary observed,
    String branch,
  );
}

/// A runtime that may also delete the local branch of a removed worktree.
abstract interface class MobileWorkspaceBranchRemovalClient {
  bool get supportsBranchRemoval;

  /// Throws [WorkspaceBranchNotMergedException] before anything is changed
  /// when the branch needs a second confirmation.
  Future<void> removeManagedWorkspaceAndBranch(
    String workspaceId,
    WorkspaceBranchRemoval branchRemoval,
  );
}

/// Existing mobile authentication; capability only describes protocol support.
abstract interface class MobileWorkspaceArchiveClient {
  bool get supportsWorkspaceArchive;
  Future<void> archiveWorkspace(String workspaceId);
  Future<WorkspaceSummary> restoreWorkspace(String workspaceId);
}

const String mobileWorkspaceSidebarParityCapability =
    'mobileWorkspaceSidebarParityV1';
const String mobileProjectManagementCapability = 'mobileProjectManagementV1';
const String mobileProjectGitFavoritesCapability =
    'mobileProjectGitFavoritesV1';

/// Optional project-scoped shared favorites. Legacy Hosts do not expose it.
abstract interface class MobileProjectBranchFavoritesClient {
  bool get supportsProjectGitFavorites;
  Future<MobileProjectBranchFavorites> loadProjectGitFavorites(
    String projectId,
  );
  Future<MobileProjectBranchFavorites> compareAndSetProjectGitFavorites({
    required String projectId,
    required MobileProjectBranchFavorites expected,
    required List<String> value,
  });
}

const String mobileTabRenameCapability = 'mobileTabRenameV1';
const String mobileTabPinCapability = 'mobileTabPinV1';
const String mobileAgentInterruptCapability = 'mobileAgentInterruptV1';
const String mobileAgentSteerCapability = 'mobileAgentSteerV1';
const String mobileAgentContextCapability = 'mobileAgentContextV1';
const String mobileAgentHistoryCapability = 'mobileAgentHistoryV1';
const String mobileAgentHistoryGlobalCapability = 'mobileAgentHistoryGlobalV1';
const String mobileAgentHistoryRecoveryCapability =
    'mobileAgentHistoryRecoveryV1';

abstract interface class MobileAgentHistoryRecoveryClient {
  bool get supportsAgentHistoryRecovery;
  Future<MobileHistoryLocation> locateAgentHistory(MobileHistorySource source);
  Future<MobileHistoryLocation> resumeAgentHistory(
    MobileHistoryResumeRequest request,
  );
}

abstract interface class MobileAgentHistoryClient {
  bool get supportsAgentHistory;
  Future<MobileHistoryAccess> loadHistoryAccess(String? workspaceId);
  Future<MobileHistorySearchResult> searchAgentHistory({
    String? workspaceId,
    required String text,
    String? provider,
  });
  Future<MobileHistoryPage> previewAgentHistory(
    MobileHistorySource source, {
    int? before,
  });
}

abstract interface class MobileAgentContextClient {
  bool get supportsAgentContext;
  Future<MobileAgentContextSnapshot> loadAgentContext(
    MobileAgentContextOwner owner,
  );
  Future<String> summarizeAgentContext(
    MobileAgentContextSnapshot snapshot, {
    required bool overall,
    String? reportAt,
  });
}

abstract interface class MobileObservedTabPinClient {
  bool get supportsTabPin;
  Future<void> setObservedTabPinned(WorkspaceTabSummary tab, bool pinned);
}

/// Plain text only; Host supplies its own bracketed paste and submit bytes.
bool isValidMobileAgentInstruction(String prompt) =>
    prompt.trim().isNotEmpty &&
    utf8.encode(prompt).length <= 4096 &&
    !RegExp(r'[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]').hasMatch(prompt);

abstract interface class MobileVerifiedAgentSteerClient {
  bool get supportsVerifiedAgentSteer;
  Future<void> steerObservedAgent(AgentPresenceSummary presence, String prompt);
}

abstract interface class MobileVerifiedAgentInterruptClient {
  bool get supportsVerifiedAgentInterrupt;
  Future<void> interruptObservedAgent(AgentPresenceSummary presence);
}

/// Optional V2 close operations use the tab observed by the caller rather
/// than looking up the newest owner just before deleting a moved PTY.
/// Kept separate from the existing interfaces so fake/older clients remain
/// source-compatible and can safely reject unsupported moved-tab closes.
abstract interface class MobileObservedTerminalTermination {
  Future<void> terminateObservedTerminal(WorkspaceTabSummary tab);
}

abstract interface class MobileObservedTabRemoval {
  Future<void> removeObservedTab(WorkspaceTabSummary tab);
}

/// A moved PTY may be closed only with the original tab/receipt and the
/// already-attached phone View token. Legacy clients must reject that close.
abstract interface class MobileObservedViewLeaseTabRemoval {
  Future<void> removeObservedTabWithViewLease(
    WorkspaceTabSummary tab,
    String expectedViewLeaseId,
  );
}

/// Optional named-view capability separate from the legacy mobile protocol.
abstract interface class MobileScopedTerminalViewLeaseClient {
  /// Old Hosts may ignore an unknown viewLeaseId field. Only the Host's
  /// authenticated capability advertisement proves it enforces the contract.
  bool get supportsNamedTerminalViewLease;

  Future<MobileTerminalSession> attachTerminalWithViewLease(
    String tabId, {
    required String viewLeaseId,
    int? cols,
    int? rows,
  });

  Future<void> detachTerminalWithViewLease(
    String sessionId, {
    required String viewLeaseId,
  });

  Future<MobileTerminalSession> restartTerminalWithViewLease(
    String tabId, {
    required String viewLeaseId,
    String? sessionId,
    required int cols,
    required int rows,
  });
}

/// The runtime can send terminal output as a binary WebSocket message instead
/// of base64 inside JSON. Feature-detected, never gated on product versions.
/// RPC wire compatibility is negotiated independently during mobile.hello.
const String mobileBinaryFramesCapability = 'binaryFrames';

/// The runtime accepts `bracketedPaste` and `deferredEnter` on `write`, so a
/// composed prompt and its Enter reach the PTY as two separate writes. Agent
/// TUIs run paste heuristics over input bursts and read a CR inside the burst
/// as a literal newline instead of a submit. Unprefixed because the host
/// capability is not mobile-scoped, same as [mobileBinaryFramesCapability].
const String terminalDeferredInputCapability = 'terminalDeferredInputV1';
const String terminalRestartCapability = 'terminalRestartV1';

/// A Host explicitly verifies mobile per-view attach/detach and guarded
/// transferred-Tab deletion. Presence does NOT enable cross-Workspace moves.
const String terminalNamedViewLeaseCapability = 'terminalNamedViewLeaseV1';
const String mobileTerminalSnapshotPrefixCapability =
    'mobileTerminalSnapshotPrefixV1';
const String mobileTerminalLargeSnapshotPrefixCapability =
    'mobileTerminalLargeSnapshotPrefixV1';
const int mobileTerminalLargeSnapshotMaxBytes = 10 * 1024 * 1024;
const int mobileTerminalLargeSnapshotTotalBytes = 16 * 1024 * 1024;
const String mobileTerminalOrderedAttachCapability =
    'mobileTerminalOrderedAttachV1';
const String mobileTerminalHistoryPageCapability =
    'mobileTerminalHistoryPageV1';
const String mobileTerminalLineCheckpointCapability =
    'mobileTerminalLineCheckpointV1';
const String mobileTerminalPortableCheckpointCapability =
    'mobileTerminalPortableCheckpointV1';

/// Optional bounded history transport. A raw page is not a screen snapshot.
abstract interface class MobileTerminalHistoryPageClient {
  bool get supportsTerminalHistoryPages;
  Future<MobileRawTerminalHistoryPage> readTerminalHistoryPage({
    required String workspaceId,
    required String tabId,
    required String sessionId,
    MobileRawTerminalHistoryPage? previous,
    int limitBytes = MobileRawTerminalHistoryPage.defaultPageBytes,
  });
}

const String runtimeHostRestartCapability = 'runtimeHostRestartV1';
const String mobileTerminalTitlesCapability = 'mobileTerminalTitlesV1';
const String mobilePortableSettingsCapability = 'mobilePortableSettingsV1';
const String mobileAgentQuotaCapability = 'mobileAgentQuotaV1';
const String mobileAgentQuotaPartialRefreshCapability =
    'agentQuotaPartialRefreshV1';
const String mobileAgentQuotaClaudeTuiCapability = 'agentQuotaClaudeTuiV1';
const String codexResetCreditsCapability = 'codexResetCreditsV1';
const String mobileHostToolsCapability = 'mobileHostToolsV1';
// Capability strings stay on the historical `aiText*` names so older runtimes
// keep advertising the same feature.
const String aiAssistWorkspaceIdentityCapability = 'aiTextWorkspaceIdentityV1';
const String aiAssistSpeechMessageCapability = 'aiTextSpeechMessageV1';
const String aiAssistAgentTitleCapability = 'aiTextAgentTitleV1';

abstract interface class MobileAgentTitleClient {
  bool get supportsAgentTitles;
  Future<void> generateAgentTitle(WorkspaceTabSummary tab);
}

const String automaticTabTitleCapability = 'automaticTabTitleV1';

/// Lets the user give up a name they gave to a tab.
abstract interface class MobileAutomaticTabTitleClient {
  bool get supportsAutomaticTabTitle;
  Future<void> useAutomaticTabTitle(WorkspaceTabSummary tab);
}

const String agentProfilePromptLaunchCapability = 'agentProfilePromptLaunchV1';
const String agentProfileLaunchIdempotencyCapability =
    'agentProfileLaunchIdempotencyV1';
const String mobileAgentTerminalCapability = 'mobileAgentTerminalV1';
const String mobileAgentTerminalReceiptCapability =
    'mobileAgentTerminalReceiptV1';

/// Optional read-only recovery, separate from legacy Agent open support.
abstract interface class MobileAgentTerminalReceiptClient {
  bool get supportsAgentTerminalReceipts;
  Future<AgentProfileLaunchResult?> findAgentTerminalReceipt({
    required String workspaceId,
    required MobileAgentTerminalChoice choice,
    required String clientMutationId,
  });
}

abstract interface class MobileAgentTerminalClient {
  bool get supportsAgentTerminals;
  Future<MobileAgentTerminalCatalog> listAgentTerminalChoices();
  Future<AgentProfileLaunchResult> openAgentTerminal({
    required String workspaceId,
    required MobileAgentTerminalChoice choice,
    required String clientMutationId,
  });
}

const String mobileCodexWorkspaceFilesCapability =
    'mobileCodexWorkspaceFilesV1';
const String mobileWorkspaceFileDiffCapability = 'mobileWorkspaceFileDiffV1';
const String mobileWorkspaceGitDiffAreaCapability =
    'mobileWorkspaceGitDiffAreaV1';
const String mobileWorkspaceGitStatusCapability = 'mobileWorkspaceGitStatusV1';
const String mobileWorkspaceGitStageCapability = 'mobileWorkspaceGitStageV1';
const String mobileWorkspaceGitCommitCapability = 'mobileWorkspaceGitCommitV1';
const String mobileWorkspaceGitSyncCapability = 'mobileWorkspaceGitSyncV1';
const String mobileWorkspaceGitBatchCapability = 'mobileWorkspaceGitBatchV1';
const String mobileWorkspaceGitStashCapability = 'mobileWorkspaceGitStashV1';
const String mobileWorkspaceGitStashPreviewCapability =
    'mobileWorkspaceGitStashPreviewV1';
const String mobileWorkspaceGitDiscardCapability =
    'mobileWorkspaceGitDiscardV1';

const String mobileWorkspaceGitIgnoreCapability = 'mobileWorkspaceGitIgnoreV1';

abstract interface class MobileWorkspaceGitIgnoreClient {
  bool get supportsWorkspaceGitIgnore;
  Future<MobileGitIgnoreReview> reviewWorkspaceGitIgnore(
    String workspaceId,
    String relativePath,
  );
  Future<MobileGitIgnoreResult> ignoreWorkspaceGitFile(
    MobileGitIgnoreReview review,
  );
}

abstract interface class MobileWorkspaceGitDiscardClient {
  bool get supportsWorkspaceGitDiscard;
  Future<MobileGitDiscardReview> reviewWorkspaceGitDiscard(
    String workspaceId,
    String relativePath,
  );
  Future<void> discardWorkspaceGitChanges(MobileGitDiscardReview observed);
}

abstract interface class MobileWorkspaceGitStashPreviewClient {
  bool get supportsWorkspaceGitStashPreview;
  Future<MobileGitStashPreview> previewWorkspaceGitStash(
    String workspaceId,
    String oid,
  );
}

const String mobileWorkspaceGitStashManageCapability =
    'mobileWorkspaceGitStashManageV1';

abstract interface class MobileWorkspaceGitBranchManageClient {
  bool get supportsWorkspaceGitBranchManage;
  Future<MobileLocalBranchCatalog> loadWorkspaceGitBranches(String workspaceId);
  Future<MobileLocalBranchCatalog> mutateWorkspaceGitBranch(
    MobileLocalBranchCatalog observed,
    MobileLocalBranchAction action,
    MobileLocalBranch source, {
    String? newBranch,
  });
}

/// Existing, authenticated history surface. No mutable catalog is returned.
abstract interface class MobileWorkspaceReadOnlyBranchClient {
  bool get supportsWorkspaceReadOnlyBranches;
  Future<List<MobileReadOnlyLocalBranch>> loadWorkspaceReadOnlyBranches(
    String workspaceId,
  );
}

/// Available when the paired Host supplies active registered worktree hints.
abstract interface class MobileWorkspaceGitBranchRemoteClient {
  bool get supportsWorkspaceGitBranchRemote;
  Future<MobileGitBranchRemoteReview> reviewWorkspaceGitBranchRemote(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitBranchRemoteAction action,
  );
  Future<String?> applyWorkspaceGitBranchRemote(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitBranchRemoteAction action,
    MobileGitBranchRemoteReview review,
  );
}

abstract interface class MobileWorkspaceGitBranchWorktreeClient {
  Future<WorkspaceSummary> resolveWorkspaceGitBranchWorktree(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch branch,
  );
}

abstract interface class MobileWorkspaceGitBranchCreateWorktreeClient {
  bool get supportsWorkspaceGitBranchWorktree;
  Future<WorkspaceCreationResult> createWorkspaceGitBranchWorktree(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
  );
}

abstract interface class MobileWorkspaceGitRemoteWorktreeClient {
  bool get supportsWorkspaceGitRemoteWorktree;
  Future<WorkspaceCreationResult> createWorkspaceGitRemoteWorktree(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    String name,
  );
}

abstract interface class MobileWorkspaceGitRemoteCheckoutClient {
  bool get supportsWorkspaceGitRemoteCheckout;
  Future<MobileGitRemoteCheckoutReview> reviewWorkspaceGitRemoteCheckout(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
  );
  Future<WorkspaceSummary> checkoutWorkspaceGitRemoteBranch(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitRemoteCheckoutReview review,
  );
}

abstract interface class MobileWorkspaceGitStashManageClient {
  bool get supportsWorkspaceGitStashManage;
  Future<MobileGitStashState> dropWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  );
  Future<MobileGitStashPopResult> popWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  );
}

abstract interface class MobileWorkspaceGitStashClient {
  bool get supportsWorkspaceGitStash;
  Future<MobileGitStashState> loadWorkspaceGitStashes(String workspaceId);
  Future<MobileGitStashState> saveWorkspaceGitStash(
    MobileGitStashState observed,
    String message,
  );
  Future<MobileGitStashState> applyWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  );
}

abstract interface class MobileWorkspaceGitSyncClient {
  bool get supportsWorkspaceGitSync;
  Future<MobileGitSyncState> loadWorkspaceGitSyncState(String workspaceId);
  Future<MobileGitSyncState> syncWorkspaceGit(
    MobileGitSyncState observed,
    MobileGitSyncAction action, {
    required String remote,
    String? remoteBranch,
  });
}

abstract interface class MobileWorkspaceGitCommitClient {
  bool get supportsWorkspaceGitCommit;
  Future<MobileGitCommitPreview> loadWorkspaceGitCommitPreview(
    String workspaceId,
  );
  Future<MobileGitStagedPatch> loadWorkspaceGitStagedPatch(
    MobileGitCommitPreview preview,
    String path,
  );
  Future<String> generateWorkspaceGitCommitMessage(
    MobileGitCommitPreview preview,
  );
  Future<String> commitWorkspaceGitStaged(
    MobileGitCommitPreview preview,
    String message,
  );
}

const String mobileWorkspaceGitHistoryCapability =
    'mobileWorkspaceGitHistoryV1';
const String mobileWorkspaceGitBranchHistoryCapability =
    'mobileWorkspaceGitBranchHistoryV1';
const String mobileWorkspaceGitHistoryPagingCapability =
    'mobileWorkspaceGitHistoryPagingV1';
const String mobileWorkspaceGitSavedBranchHistoryCapability =
    'mobileWorkspaceGitSavedBranchHistoryV1';
const String mobileWorkspaceGitSavedBranchRefreshCapability =
    'mobileWorkspaceGitSavedBranchRefreshV1';
const String mobileWorkspaceGitCompareCapability =
    'mobileWorkspaceGitCompareV1';

/// Full context is opt-in and advertised by the authenticated Host.
const String mobileWorkspaceGitFullContextCapability =
    'mobileWorkspaceGitFullContextV1';
const String mobileWorkspaceDirectoryBrowseCapability =
    'mobileWorkspaceDirectoryBrowseV1';
const String mobileWorkspaceDirectoryViewCapability =
    'mobileWorkspaceDirectoryViewV1';
const String mobileWorkspaceImagePreviewCapability =
    'mobileWorkspaceImagePreviewV1';
const String mobileWorkspaceMediaPreviewCapability =
    'mobileWorkspaceMediaPreviewV1';
const String mobileWorkspaceTextEditCapability = 'mobileWorkspaceTextEditV1';
const String mobileWorkspaceTextCreateCapability =
    'mobileWorkspaceTextCreateV1';
const String mobileWorkspaceDirectoryCreateCapability =
    'mobileWorkspaceDirectoryCreateV1';
const String mobileWorkspaceRegularRenameCapability =
    'mobileWorkspaceRegularRenameV1';
const String mobileWorkspaceRegularMoveCapability =
    'mobileWorkspaceRegularMoveV1';
const String mobileWorkspaceRegularCopyCapability =
    'mobileWorkspaceRegularCopyV1';
const String mobileWorkspaceDirectoryRelocateCapability =
    'mobileWorkspaceDirectoryRelocateV1';
const String mobileWorkspaceDirectoryCopyCapability =
    'mobileWorkspaceDirectoryCopyV1';
const String mobileWorkspaceTextRenameCapability =
    'mobileWorkspaceTextRenameV1';
const String mobileWorkspaceTextTrashCapability = 'mobileWorkspaceTextTrashV1';
const String mobileWorkspaceNativeTrashCapability =
    'mobileWorkspaceNativeTrashV1';
const String mobileWorkspaceCrossVolumeTrashCapability =
    'mobileWorkspaceCrossVolumeTrashV1';
const String mobileWorkspaceTextMoveCapability = 'mobileWorkspaceTextMoveV1';
const String mobilePromptFileUploadCapability = 'mobilePromptFileUploadV1';
const String mobilePromptAttachmentReadCapability =
    'mobilePromptAttachmentReadV1';

class const MobileRuntimeEvent(
  final String name,
  final Map<String, Object?> payload,
);

class const MobileTerminalOutputEvent(
  final String sessionId,
  final Uint8List data, {
  this.replacesScrollback = false,
  this.snapshotCols,
  final int? snapshotRows,
  this.catchesUp = false,
}) {
  /// Written while this client had paused the output, and sent afterwards. A
  /// terminal query in it was asked long ago, so nobody waits for the answer.
  final bool catchesUp;

  /// A `delta: false` resume answer: the host could no longer place this client
  /// in the output stream, so these bytes replace the emulator contents instead
  /// of being appended to them.
  final bool replacesScrollback;

  /// The size the replacing snapshot was written at, when the host states one.
  /// Only meaningful alongside [replacesScrollback].
  final int? snapshotCols;
}

/// Local, one-consumer handoff opened at the ordered Host reply boundary.
abstract interface class MobileTerminalAttachmentOutput {
  Stream<MobileTerminalOutputEvent> get stream;
  void discard();
}

const int defaultTerminalCols = 80;
const int defaultTerminalRows = 24;

/// Optional local memory-pressure hook. This does not detach a live PTY or
/// invalidate an authenticated in-flight response needed by the current view.
abstract interface class MobileTerminalCacheControl {
  void discardTerminalSnapshotCache();
}

/// Stops the output of a terminal nobody can see.
abstract interface class MobileTerminalOutputControl {
  /// While paused, the Host keeps what is written. Resuming sends exactly what
  /// was missed, or a snapshot when that is too much, before anything newer.
  Future<void> setTerminalOutputPaused(String sessionId, bool paused);
}

abstract interface class MobileTerminalClient {
  Stream<MobileRuntimeEvent> get events;
  Stream<MobileTerminalOutputEvent> get terminalOutput;
  bool get supportsTerminalTitles;
  bool get supportsTerminalRestart;

  /// Whether [writeTerminal] may use `bracketedPaste` and `deferredEnter`.
  bool get supportsDeferredTerminalInput;

  /// Cheap round trip that proves this connection is still usable. Returning
  /// to the foreground does not, by itself, mean a session was lost, and a
  /// blind re-attach costs the tab its loading state.
  Future<void> probeConnection();

  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId);
  Future<MobileTerminalSession> createTerminal(
    String workspaceId, {
    String? title,
    int cols,
    int rows,
    bool autoCloseOnSuccess = false,
  });

  /// Attaches to [tabId]'s session, claiming the viewport driver seat.
  ///
  /// [cols] and [rows] are null until the terminal has been laid out, and stay
  /// off the request when they are: the host resizes the live PTY to whatever
  /// viewport a phone claims, so sending a placeholder resizes the session
  /// twice per tab open and makes a full-screen agent redraw itself at a
  /// geometry nobody is looking at.
  Future<MobileTerminalSession> attachTerminal(
    String tabId, {
    int? cols,
    int? rows,
  });
  Future<MobileTerminalSession> restartTerminal(
    String tabId, {
    String? sessionId,
    int cols,
    int rows,
  });

  /// Raw keystrokes pass both flags as false. A composed prompt sets
  /// [deferredEnter] so the host writes the submit CR separately, and
  /// [bracketedPaste] when the text carries newlines or other control
  /// characters that a line editor would otherwise treat as accept-line.
  Future<void> writeTerminal(
    String sessionId,
    List<int> bytes, {
    bool bracketedPaste = false,
    bool deferredEnter = false,
  });
  Future<void> resizeTerminal(String sessionId, int cols, int rows);
  Future<void> detachTerminal(String sessionId);
  Future<void> terminateSession(String sessionId);
}

abstract interface class MobileCodexWorkspaceClient {
  bool get supportsCodexWorkspaceFiles;
  bool get supportsWorkspaceGitHistory;
  bool get supportsWorkspaceGitCompare;
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  });
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitRevisionPatch({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
  });
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistory(
    String workspaceId, {
    int limit = 60,
  });
  bool get supportsWorkspaceGitStage;
  Future<void> stageWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    required bool stage,
  });
  bool get supportsWorkspaceTextEdit;
  bool get supportsWorkspaceTextCreate;
  bool get supportsWorkspaceDirectoryCreate;
  Future<String> createWorkspaceDirectory({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
  });
  bool get supportsWorkspaceTextRename;
  bool get supportsWorkspaceRegularRename;
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularRename({
    required String workspaceId,
    required String relativePath,
    required String newName,
  });
  Future<String> renameWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  );
  bool get supportsWorkspaceDirectoryCopy;
  Future<MobileWorkspaceDirectoryRelocationReview>
  selectWorkspaceDirectoryCopy({
    required String workspaceId,
    required String relativePath,
  });
  Future<MobileWorkspaceDirectoryRelocationReview>
  reviewWorkspaceDirectoryCopy({
    required MobileWorkspaceDirectoryRelocationReview source,
    required String destinationDirectory,
    required String newName,
  });
  Future<String> copyWorkspaceDirectory(
    MobileWorkspaceDirectoryRelocationReview review,
  );
  bool get supportsWorkspaceDirectoryRelocate;
  Future<MobileWorkspaceDirectoryRelocationReview>
  selectWorkspaceDirectoryRelocation({
    required String workspaceId,
    required String relativePath,
  });
  Future<MobileWorkspaceDirectoryRelocationReview>
  reviewWorkspaceDirectoryRelocation({
    required MobileWorkspaceDirectoryRelocationReview source,
    required String destinationDirectory,
    required String newName,
  });
  Future<String> relocateWorkspaceDirectory(
    MobileWorkspaceDirectoryRelocationReview review,
  );
  bool get supportsWorkspaceRegularCopy;
  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularCopy({
    required String workspaceId,
    required String relativePath,
  });
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularCopy({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
    required String newName,
  });
  Future<String> copyWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  );
  bool get supportsWorkspaceRegularMove;
  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularMove({
    required String workspaceId,
    required String relativePath,
  });
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularMove({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
  });
  Future<String> moveWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  );
  bool get supportsWorkspaceTextMove;
  Future<String> moveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String destinationDirectory,
    required String expectedSha256,
  });
  bool get supportsWorkspaceNativeTrash;
  bool get supportsWorkspaceCrossVolumeTrash;
  Future<MobileWorkspaceNativeTrashReview> reviewWorkspaceNativeTrash({
    required String workspaceId,
    required String relativePath,
    required bool isDirectory,
  });
  Future<MobileWorkspaceTrashEntry> moveWorkspaceNativeToTrash(
    MobileWorkspaceNativeTrashReview review, {
    bool allowCrossVolume = false,
  });
  Future<MobileWorkspaceTrashList> listWorkspaceNativeTrash(String workspaceId);
  Future<String> restoreWorkspaceNativeFromTrash({
    required String workspaceId,
    required MobileWorkspaceTrashEntry item,
    bool allowCrossVolume = false,
  });
  bool get supportsWorkspaceTextTrash;
  Future<MobileWorkspaceTrashEntry> moveWorkspaceTextToTrash({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
  });
  Future<MobileWorkspaceTrashList> listWorkspaceTextTrash(String workspaceId);
  Future<String> restoreWorkspaceTextFromTrash({
    required String workspaceId,
    required String trashId,
  });
  Future<String> renameWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String newName,
    required String expectedSha256,
  });
  Future<MobileWorkspaceTextSaveResult> createWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String text,
  });
  Future<MobileWorkspaceTextSaveResult> saveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
    required String text,
  });
  bool get supportsWorkspaceDirectoryBrowse;
  bool get supportsWorkspaceDirectoryView;
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  });
  bool get supportsWorkspaceGitStatus;
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId, {
    bool initial = false,
  });
  bool get supportsPromptFileUpload;
  bool get supportsPromptAttachmentRead;
  Future<MobileWorkspaceQuickOpenSession> startWorkspaceQuickOpen(
    String workspaceId, {
    String? cwd,
  });
  Future<List<MobileWorkspaceQuickOpenMatch>> searchWorkspaceQuickOpen(
    MobileWorkspaceQuickOpenSession session,
    String query, {
    int limit = 20,
  });
  Future<void> stopWorkspaceQuickOpen(MobileWorkspaceQuickOpenSession session);
  bool get supportsWorkspaceImagePreview;
  bool get supportsWorkspaceMediaPreview;
  Future<MobileWorkspaceMediaReceipt> previewWorkspaceMedia({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required int maxEdge,
  });
  Future<MobileWorkspaceImageReceipt> previewWorkspaceImage({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required int maxEdge,
  });
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  });
  Future<MobileWorkspaceFileRange> readPromptAttachment({
    required String path,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  });
  Future<PromptFileUploadResult> uploadPromptFile({
    required String name,
    required int sizeBytes,
    required Stream<List<int>> Function() openRead,
  });
}

const mobileWorkspaceContentSearchCapability = 'mobileWorkspaceContentSearchV1';

abstract interface class MobileWorkspaceContentSearchClient {
  bool get supportsWorkspaceContentSearch;
  Future<MobileWorkspaceContentSearchResult> searchWorkspaceContent({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  });
}

const mobileWorkspaceContentCursorCapability = 'mobileWorkspaceContentCursorV1';

abstract interface class MobileWorkspaceContentCursorClient {
  bool get supportsWorkspaceContentCursor;
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentCursor({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  });
  Future<MobileWorkspaceContentCursorPage> nextWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
    int page,
  );
  Future<void> cancelWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
  );
}

const mobileWorkspaceFilenameCursorCapability =
    'mobileWorkspaceFilenameCursorV1';
const mobileWorkspaceFilenameRefreshCapability =
    'mobileWorkspaceFilenameRefreshV1';
const mobileWorkspaceWatchCapability = 'mobileWorkspaceWatchV1';

abstract interface class MobileWorkspaceFilenameCursorClient {
  bool get supportsWorkspaceFilenameCursor;
  bool get supportsWorkspaceFilenameRefresh;
  Future<MobileWorkspaceFilenameCursorPage> startWorkspaceFilenameCursor({
    required String workspaceId,
    required String query,
    required bool showHidden,
    bool fresh = false,
  });
  Future<MobileWorkspaceFilenameCursorPage> nextWorkspaceFilenameCursor(
    MobileWorkspaceFilenameCursorPage previous,
  );
  Future<void> cancelWorkspaceFilenameCursor(String sessionId);
}

const mobileWorkspaceContentOptionsCapability =
    'mobileWorkspaceContentOptionsV1';

abstract interface class MobileWorkspaceContentOptionsClient
    implements MobileWorkspaceContentCursorClient {
  bool get supportsWorkspaceContentOptions;
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentWithOptions({
    required String workspaceId,
    required String query,
    required MobileWorkspaceContentSearchOptions options,
    bool caseSensitive = false,
  });
}

/// Workspace listing and mutation surface consumed by the workbench
/// controllers; kept as an interface so tests can fake the runtime.
abstract interface class MobileWorkspaceClient {
  Stream<MobileRuntimeEvent> get events;
  bool get supportsWorkspaceMutations;
  bool get supportsWorkspaceSidebarParity;
  bool get supportsTabRename;
  bool get supportsPromptWorkspaceCreation;
  bool get supportsIdempotentAgentProfileLaunch;
  bool get supportsPromptImageUpload;
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot();
  Future<MobileViewPrefs> loadWorkbenchViewPrefs();
  Future<MobileViewPrefs> updateWorkbenchViewPrefs(MobileViewPrefs prefs);
  Future<List<AgentPresenceSummary>> listAgentPresence();
  Future<List<ProjectSummary>> listProjects();
  Future<ProjectBranches> listBranches(String projectId);
  Future<List<AgentProfileSummary>> listAgentProfiles();
  Future<GeneratedWorkspaceIdentity> generateWorkspaceIdentity({
    required String operationId,
    required String projectId,
    required String prompt,
  });
  Future<void> cancelWorkspaceIdentity(String operationId);
  Future<PromptImageUploadResult> uploadPromptImage({
    required String format,
    required int sizeBytes,
    required Stream<List<int>> Function() openRead,
  });
  Future<AgentProfileLaunchResult> launchAgentProfile({
    required String workspaceId,
    required String profileId,
    required String prompt,
    required String clientMutationId,
  });
  Future<List<WorkspaceSummary>> listWorkspaces();
  Future<void> setWorkspacePinned(String workspaceId, bool isPinned);
  Future<void> linkWorkspaces({
    required String parentWorkspaceId,
    required String childWorkspaceId,
  });
  Future<void> unlinkWorkspaces({
    required String parentWorkspaceId,
    required String childWorkspaceId,
  });
  Future<WorkspaceCreationResult> createManagedWorkspace({
    required String projectId,
    required String branch,
    String? sourceBranch,
    bool reuseExistingBranch = false,
    String? name,
    String? parentWorkspaceId,
  });

  /// The runtime keeps the branch and refuses a worktree with uncommitted
  /// files, whatever [deleteBranch] says. A runtime from before that rule only
  /// does so for [deleteBranch] false and a given [expectedCleanPath].
  Future<void> removeManagedWorkspace(
    String workspaceId, {
    bool? deleteBranch,
    String? expectedCleanPath,
  });
  Future<List<String>> cascadePreview(String workspaceId);
  Future<void> removeTab(String tabId);
  Future<WorkspaceTabSummary> renameTab(String tabId, String title);
  Future<WorkspaceSummary> renameWorkspace(String workspaceId, String name);
  Future<void> sleepWorkspace(String workspaceId);
  Future<String?> workspaceRepositoryRemoteUrl(String workspaceId);
  Future<WorkspaceTagSummary> createWorkspaceTag(String name, {String? color});
  Future<void> removeWorkspaceTag(String tagId);
  Future<WorkspaceSummary> setWorkspaceTags(
    String workspaceId,
    List<String> tagIds,
  );
}

abstract interface class MobileWorkspaceSectionClient {
  bool get supportsWorkspaceSections;
  Future<List<WorkspaceSectionSummary>> listWorkspaceSections();
  Future<void> createWorkspaceSection(String name, String workspaceId);
  Future<void> setWorkspaceSection(String workspaceId, String? sectionId);
  Future<void> removeWorkspaceSection(String sectionId);
}
