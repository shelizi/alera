import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_context.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';

import 'dart:convert';

import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/core/mobile_protocol.dart';
import 'package:alera_mobile/src/features/runtime/domain/prompt_image_upload.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_creation_result.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_integration.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_branch_removal.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart'
    show MobileRuntimeConflictException;
import 'package:logging/logging.dart';

// Managed workspace lifecycle mirrors the desktop client timeouts
// (lib/src/features/workbench/infra/runtime_managed_workspace_client.dart).
const Duration _managedWorkspaceCreateTimeout = Duration(minutes: 30);
const Duration _managedWorkspaceRemoveTimeout = Duration(minutes: 10);

mixin MobileRuntimeWorkspaceClient
    implements
        MobileObservedTabRemoval,
        MobileObservedViewLeaseTabRemoval,
        MobileObservedTabPinClient,
        MobileAgentContextClient,
        MobileAgentTerminalClient,
        MobileAgentTerminalReceiptClient,
        MobileAgentHistoryClient,
        MobileAgentHistoryRecoveryClient,
        MobileWorkspaceArchiveClient,
        MobileWorkspaceBranchSwitchClient,
        MobileWorkspaceBranchRemovalClient,
        MobileWorkspaceGitBranchCreateWorktreeClient,
        MobileWorkspaceGitRemoteWorktreeClient {
  Set<String> get runtimeCapabilities;

  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]);

  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]);

  Future<List<Object?>> requestList(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
  ]);

  @override
  bool get supportsWorkspaceBranchSwitch =>
      runtimeCapabilities.contains(mobileWorkspaceBranchSwitchCapability);

  @override
  Future<WorkspaceSummary> switchWorkspaceBranch(
    WorkspaceSummary observed,
    String branch,
  ) async {
    if (!supportsWorkspaceBranchSwitch) {
      throw UnsupportedError('Update the Host for in-place branch switching.');
    }
    if (observed.isArchived ||
        observed.status != 'active' ||
        observed.branch == null ||
        observed.branch!.isEmpty ||
        observed.id.isEmpty ||
        observed.projectId.isEmpty ||
        observed.path.isEmpty ||
        branch.trim().isEmpty ||
        branch != branch.trim()) {
      throw ArgumentError(
        'An active workspace and exact branch names are required.',
      );
    }
    final switched = WorkspaceSummary.fromJson(
      await requestMap('mobile.workspace.switchBranch', {
        'id': observed.id,
        'branch': branch,
        'expectedProjectId': observed.projectId,
        'expectedPath': observed.path,
        'expectedBranch': observed.branch,
      }, const Duration(minutes: 2)),
    );
    if (switched.id != observed.id ||
        switched.projectId != observed.projectId ||
        switched.path != observed.path ||
        switched.branch != branch ||
        switched.isArchived ||
        switched.status != 'active') {
      throw StateError('Host did not confirm the exact workspace and branch.');
    }
    return switched;
  }

  @override
  bool get supportsWorkspaceArchive =>
      runtimeCapabilities.contains(mobileWorkspaceArchiveCapability);

  @override
  Future<void> archiveWorkspace(String workspaceId) async {
    if (!supportsWorkspaceArchive) {
      throw UnsupportedError('Update the Host for workspace archive.');
    }
    if (workspaceId.trim().isEmpty) {
      throw ArgumentError('Workspace identity is required.');
    }
    final response = await requestMap('workspace.archive', {
      'workspaceId': workspaceId,
    }, _managedWorkspaceRemoveTimeout);
    if (response['workspaceId'] != workspaceId ||
        response['archived'] != true) {
      throw StateError('Host did not confirm the selected workspace archive.');
    }
  }

  @override
  Future<WorkspaceSummary> restoreWorkspace(String workspaceId) async {
    if (!supportsWorkspaceArchive) {
      throw UnsupportedError('Update the Host for workspace restore.');
    }
    if (workspaceId.trim().isEmpty) {
      throw ArgumentError('Workspace identity is required.');
    }
    final restored = WorkspaceSummary.fromJson(
      await requestMap('workspace.setArchived', {
        'id': workspaceId,
        'archived': false,
      }),
    );
    if (restored.id != workspaceId ||
        restored.isArchived ||
        restored.status != 'active') {
      throw StateError('Host did not confirm the selected workspace restore.');
    }
    return restored;
  }

  @override
  bool get supportsAgentHistory =>
      runtimeCapabilities.contains(mobileAgentHistoryCapability) &&
      runtimeCapabilities.contains(mobileAgentHistoryGlobalCapability);

  @override
  bool get supportsAgentHistoryRecovery =>
      supportsAgentHistory &&
      runtimeCapabilities.contains(mobileAgentHistoryRecoveryCapability);

  void _requireRecoverySupport() {
    if (!supportsAgentHistoryRecovery) {
      throw UnsupportedError('Update the paired Host for history recovery.');
    }
  }

  @override
  Future<MobileHistoryLocation> locateAgentHistory(
    MobileHistorySource source,
  ) async {
    _requireRecoverySupport();
    if (!source.valid) {
      throw ArgumentError('Invalid native history source.');
    }
    final result = MobileHistoryLocation.fromJson(
      await requestMap(
        'mobile.agentHistory.locate',
        source.toJson(),
        const Duration(seconds: 45),
      ),
    );
    if (!source.matches(result.source)) {
      throw StateError('Located historical source changed.');
    }
    return result;
  }

  @override
  Future<MobileHistoryLocation> resumeAgentHistory(
    MobileHistoryResumeRequest request,
  ) async {
    _requireRecoverySupport();
    if (!request.source.valid ||
        request.profileId.trim().isEmpty ||
        request.mutationId.length != 36) {
      throw ArgumentError('Invalid exact history recovery request.');
    }
    final result = MobileHistoryLocation.fromJson(
      await requestMap(
        'mobile.agentHistory.resume',
        request.toJson(),
        const Duration(minutes: 2),
      ),
      resume: true,
    );
    if (!request.source.matches(result.source) || !result.found) {
      throw StateError('Host did not confirm the exact recovered Tab.');
    }
    return result;
  }

  void _requireHistorySupport() {
    if (!supportsAgentHistory) {
      throw UnsupportedError('Update the paired Host for history search.');
    }
  }

  @override
  Future<MobileHistoryAccess> loadHistoryAccess(String? workspaceId) async {
    _requireHistorySupport();
    final result = MobileHistoryAccess.fromJson(
      await requestMap('mobile.agentHistory.access', {
        'workspaceId': ?workspaceId,
      }),
    );
    if (result.workspaceId != workspaceId) {
      throw StateError('History access scope changed.');
    }
    return result;
  }

  @override
  Future<MobileHistorySearchResult> searchAgentHistory({
    String? workspaceId,
    required String text,
    String? provider,
  }) async {
    _requireHistorySupport();
    if ((workspaceId != null && workspaceId.trim().isEmpty) ||
        text.trim().isEmpty ||
        text.runes.length > 256 ||
        (provider != null && !const {'claude', 'codex'}.contains(provider))) {
      throw ArgumentError('Invalid scoped history search.');
    }
    final result = MobileHistorySearchResult.fromJson(
      await requestMap('mobile.agentHistory.search', {
        'workspaceId': ?workspaceId,
        'text': text,
        'provider': ?provider,
        'maxResults': 100,
      }, const Duration(seconds: 45)),
    );
    if (result.workspaceId != workspaceId ||
        (provider != null &&
            result.items.any((hit) => hit.source.provider != provider))) {
      throw StateError('History search scope changed.');
    }
    return result;
  }

  @override
  Future<MobileHistoryPage> previewAgentHistory(
    MobileHistorySource source, {
    int? before,
  }) async {
    _requireHistorySupport();
    if (!source.valid || (before != null && before <= 0)) {
      throw ArgumentError('Invalid native history identity or cursor.');
    }
    final result = MobileHistoryPage.fromJson(
      await requestMap('mobile.agentHistory.preview', {
        ...source.toJson(),
        'before': ?before,
        'maxMessages': 30,
      }, const Duration(seconds: 45)),
    );
    if (!source.matches(result.source) ||
        (before != null &&
            result.nextBefore != null &&
            result.nextBefore! >= before)) {
      throw StateError('Historical message source or cursor changed.');
    }
    return result;
  }

  @override
  bool get supportsAgentContext =>
      runtimeCapabilities.contains(mobileAgentContextCapability);

  @override
  Future<MobileAgentContextSnapshot> loadAgentContext(
    MobileAgentContextOwner owner,
  ) async {
    if (!supportsAgentContext) {
      throw UnsupportedError('Update the paired Host for Agent Context.');
    }
    if (!owner.valid) {
      throw ArgumentError('An exact Agent Context owner is required.');
    }
    final result = MobileAgentContextSnapshot.fromJson(
      await requestMap('mobile.agentContext.get', owner.toJson()),
    );
    if (!owner.matches(result.owner)) {
      throw StateError('Agent Context owner changed.');
    }
    return result;
  }

  @override
  Future<String> summarizeAgentContext(
    MobileAgentContextSnapshot snapshot, {
    required bool overall,
    String? reportAt,
  }) async {
    if (!supportsAgentContext) {
      throw UnsupportedError('Update the paired Host for Agent Context.');
    }
    final guard = snapshot.summaryGuard;
    if (!snapshot.owner.valid ||
        guard == null ||
        !snapshot.overview.hasReport ||
        (!overall &&
            !snapshot.overview.timeline.any(
              (item) => item.kind == 'report' && item.at == reportAt,
            ))) {
      throw StateError('Refresh the retained report before summarizing.');
    }
    final result = await requestMap('mobile.agentContext.summarize', {
      ...snapshot.owner.toJson(),
      'summaryGuard': guard,
      'overall': overall,
      if (!overall) 'reportAt': reportAt,
    });
    if (result['queued'] != true) {
      throw StateError('Host did not confirm the summary request.');
    }
    return result.requiredString('requestId');
  }

  bool get supportsAgentTitles =>
      runtimeCapabilities.contains(aiAssistAgentTitleCapability);

  Future<void> generateAgentTitle(WorkspaceTabSummary tab) async {
    await request('aiText.agentTitle.generate', <String, Object?>{
      'tabId': tab.id,
      'expectedConversationId': tab.payload['agentTitleConversationId'],
      'expectedRevision': tab.payload['agentTitleRevision'],
    }, const Duration(minutes: 11));
  }

  bool get supportsAutomaticTabTitle =>
      runtimeCapabilities.contains(automaticTabTitleCapability);

  Future<void> useAutomaticTabTitle(WorkspaceTabSummary tab) async {
    await request('tab.useAutomaticTitle', <String, Object?>{'id': tab.id});
  }

  bool get supportsWorkspaceMutations =>
      runtimeCapabilities.contains(mobileWorkspaceMutationsCapability);

  bool get supportsPromptWorkspaceCreation =>
      runtimeCapabilities.contains(aiAssistWorkspaceIdentityCapability) &&
      runtimeCapabilities.contains(agentProfilePromptLaunchCapability);

  bool get supportsIdempotentAgentProfileLaunch =>
      runtimeCapabilities.contains(agentProfileLaunchIdempotencyCapability);

  bool get supportsPromptImageUpload =>
      runtimeCapabilities.contains(mobilePromptImageUploadCapability);

  bool get supportsSpeechMessageProcessing =>
      runtimeCapabilities.contains(aiAssistSpeechMessageCapability);

  @override
  bool get supportsTabPin =>
      runtimeCapabilities.contains(mobileTabPinCapability);

  @override
  Future<void> setObservedTabPinned(
    WorkspaceTabSummary tab,
    bool pinned,
  ) async {
    if (!supportsTabPin) {
      throw UnsupportedError('Update the Host for shared Terminal pins.');
    }
    if (!tab.canPin) {
      throw StateError('Refresh the observed Terminal before pinning.');
    }
    final result = WorkspaceTabSummary.fromJson(
      await requestMap('mobile.tab.pin.cas', {
        'workspaceId': tab.workspaceId,
        'id': tab.id,
        'expectedUpdatedAt': tab.updatedAtRevision,
        'expectedPinned': tab.isPinned,
        'expectedTerminalSessionId': tab.payload['terminalSessionId'],
        'pinned': pinned,
      }),
    );
    if (result.id != tab.id ||
        result.workspaceId != tab.workspaceId ||
        !result.isTerminal ||
        result.terminalSessionId != tab.terminalSessionId ||
        !result.canPin ||
        result.isPinned != pinned) {
      throw StateError('Host did not confirm the observed Terminal pin.');
    }
  }

  Future<void> setWorkspacePinned(String workspaceId, bool isPinned) async {
    await request('workspace.setPinned', <String, Object?>{
      'id': workspaceId,
      'isPinned': isPinned,
    });
  }

  Future<void> linkWorkspaces({
    required String parentWorkspaceId,
    required String childWorkspaceId,
  }) async {
    await request('workspaceRelation.link', <String, Object?>{
      'parentWorkspaceId': parentWorkspaceId,
      'childWorkspaceId': childWorkspaceId,
    });
  }

  Future<void> unlinkWorkspaces({
    required String parentWorkspaceId,
    required String childWorkspaceId,
  }) async {
    await request('workspaceRelation.unlink', <String, Object?>{
      'parentWorkspaceId': parentWorkspaceId,
      'childWorkspaceId': childWorkspaceId,
    });
  }

  @override
  bool get supportsWorkspaceGitBranchWorktree =>
      runtimeCapabilities.contains(mobileWorkspaceGitBranchWorktreeCapability) &&
      runtimeCapabilities.contains(mobileWorkspaceGitBranchManageCapability);

  @override
  Future<WorkspaceCreationResult> createWorkspaceGitBranchWorktree(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
  ) async {
    if (!supportsWorkspaceGitBranchWorktree) {
      throw UnsupportedError('Reviewed branch worktrees unavailable');
    }
    final review = observed.reviewNewWorktree(source);
    final payload = await requestMap(
      'workspace.createManaged',
      {
        'projectId': observed.projectId,
        'branch': source.name,
        'reuseExistingBranch': true,
        'reviewedExistingBranch': review,
        'deferSetup': true,
      },
      _managedWorkspaceCreateTimeout,
    );
    final receipt = asJsonMap(payload['reviewedExistingBranch']);
    final result = WorkspaceCreationResult.fromJson(payload);
    if (receipt.length != review.length ||
        review.entries.any((entry) => receipt[entry.key] != entry.value) ||
        !observed.matchesNewWorktree(source, result.workspace)) {
      throw StateError('Worktree creation receipt does not match review');
    }
    return result;
  }

  @override
  bool get supportsWorkspaceGitRemoteWorktree =>
      runtimeCapabilities.contains(mobileWorkspaceGitRemoteWorktreeCapability) &&
      supportsWorkspaceGitBranchWorktree;

  @override
  Future<WorkspaceCreationResult> createWorkspaceGitRemoteWorktree(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    String name,
  ) async {
    if (!supportsWorkspaceGitRemoteWorktree) {
      throw UnsupportedError('Reviewed remote worktrees unavailable');
    }
    final review = observed.reviewRemoteWorktree(source, name);
    final payload = await requestMap(
      'workspace.createManaged',
      {
        'projectId': observed.projectId,
        'branch': name,
        'sourceBranch': source.name,
        'reuseExistingBranch': false,
        'reviewedExistingBranch': review,
        'deferSetup': true,
      },
      _managedWorkspaceCreateTimeout,
    );
    final receipt = asJsonMap(payload['reviewedExistingBranch']);
    final result = WorkspaceCreationResult.fromJson(payload);
    if (receipt.length != review.length ||
        review.entries.any((entry) => receipt[entry.key] != entry.value) ||
        !observed.matchesRemoteWorktree(source, name, result.workspace)) {
      throw StateError('Remote worktree creation receipt does not match review');
    }
    return result;
  }

  Future<WorkspaceCreationResult> createManagedWorkspace({
    required String projectId,
    required String branch,
    String? sourceBranch,
    bool reuseExistingBranch = false,
    String? name,
    String? parentWorkspaceId,
  }) async {
    final payload = await requestMap(
      'workspace.createManaged',
      <String, Object?>{
        'projectId': projectId,
        'branch': branch,
        'reuseExistingBranch': reuseExistingBranch,
        if (!reuseExistingBranch && sourceBranch != null)
          'sourceBranch': sourceBranch,
        'name': ?name,
        'parentWorkspaceId': ?parentWorkspaceId,
        // Older hosts ignore this and keep running setup inline. Newer hosts
        // return a portable command that mobile starts in a Setup terminal.
        'deferSetup': true,
      },
      _managedWorkspaceCreateTimeout,
    );
    return WorkspaceCreationResult.fromJson(payload);
  }

  Future<WorkspaceCreationResult> createManagedWorkspaceAtCommit({
    required String projectId,
    required String branch,
    required String commitOid,
    String? name,
  }) async {
    if (!runtimeCapabilities.contains(
      mobileWorkspaceGitCommitActionsCapability,
    )) {
      throw UnsupportedError(
        'Update the paired Host for exact commit worktrees.',
      );
    }
    if (!RegExp(r'^[0-9a-f]{40}$').hasMatch(commitOid)) {
      throw ArgumentError('A full commit ID is required.');
    }
    final payload = await requestMap(
      'workspace.createManaged',
      <String, Object?>{
        'projectId': projectId,
        'branch': branch,
        'sourceCommitOid': commitOid,
        'reuseExistingBranch': false,
        'name': ?name,
        'deferSetup': true,
      },
      _managedWorkspaceCreateTimeout,
    );
    final result = WorkspaceCreationResult.fromJson(payload);
    if (result.workspace.projectId != projectId ||
        result.workspace.branch != branch ||
        result.workspace.sourceBranch != commitOid ||
        result.workspace.reusesExistingBranch ||
        result.workspace.isMain ||
        result.workspace.isArchived) {
      throw StateError(
        'Worktree creation not confirmed. Refresh workspaces before retrying.',
      );
    }
    return result;
  }

  Future<void> removeManagedWorkspace(
    String workspaceId, {
    bool? deleteBranch,
    String? expectedCleanPath,
  }) async {
    await request('workspace.removeManaged', <String, Object?>{
      'id': workspaceId,
      'deleteBranch': ?deleteBranch,
      'expectedCleanPath': ?expectedCleanPath,
    }, _managedWorkspaceRemoveTimeout);
  }

  @override
  bool get supportsBranchRemoval =>
      runtimeCapabilities.contains(workspaceRemovalBranchChoiceCapability);

  @override
  Future<void> removeManagedWorkspaceAndBranch(
    String workspaceId,
    WorkspaceBranchRemoval branchRemoval,
  ) async {
    try {
      await request('workspace.removeManaged', <String, Object?>{
        'id': workspaceId,
        'removeBranch': true,
        'confirmedUnmergedTip': branchRemoval.confirmedUnmergedTip,
      }, _managedWorkspaceRemoveTimeout);
    } on MobileRuntimeConflictException catch (error) {
      throw WorkspaceBranchNotMergedException.fromConflict(
            error.code,
            error.details,
          ) ??
          error;
    }
  }

  Future<List<String>> cascadePreview(String workspaceId) async {
    final payload = await requestMap(
      'workspaceCascade.preview',
      <String, Object?>{
        'workspaceIds': <String>[workspaceId],
        'includeDescendants': true,
      },
    );
    return payload.stringList('workspaceIds');
  }

  Future<void> removeTab(String tabId) async {
    await request('tab.remove', <String, Object?>{'id': tabId});
  }

  @override
  Future<void> removeObservedTab(WorkspaceTabSummary tab) async {
    if (tab.hasTransferEvidence) {
      // The ordinary (unscoped) RPC has no attached per-view authorization.
      // A malformed/null record must never be reinterpreted as legacy.
      throw StateError(
        'Transferred Tab removal requires its original authenticated View lease and a valid receipt.',
      );
    }
    await request('tab.remove', <String, Object?>{
      'id': tab.id,
      'expectedWorkspaceId': tab.workspaceId,
    });
  }

  @override
  Future<void> removeObservedTabWithViewLease(
    WorkspaceTabSummary tab,
    String expectedViewLeaseId,
  ) async {
    if (!runtimeCapabilities.contains(terminalNamedViewLeaseCapability)) {
      // Unknown JSON keys can be ignored by an older Host. A newer app may
      // only close transferred PTYs on a Host that advertises enforcement.
      throw StateError(
        'This Host does not verify view-bound transferred Terminal removal.',
      );
    }
    if (!tab.isTerminal ||
        !tab.hasTransferEvidence ||
        tab.hasMalformedTransferEvidence ||
        expectedViewLeaseId.trim().isEmpty) {
      throw StateError('Moved Terminal requires an observed live mobile view.');
    }
    final originalMutationId = tab.observedTransferMutationId;
    if (originalMutationId == null) {
      throw StateError('Moved Terminal has an invalid original receipt.');
    }
    // Host tab.remove owns both deletion and live PTY teardown. Never
    // terminate first: that would erase proof of the original PTY instance.
    await request('tab.remove', <String, Object?>{
      'id': tab.id,
      'expectedWorkspaceId': tab.workspaceId,
      'expectedTransferMutationId': originalMutationId,
      'expectedViewLeaseId': expectedViewLeaseId,
    });
  }

  Future<List<ProjectSummary>> listProjects() async {
    final payload = await requestList('project.list');
    return <ProjectSummary>[
      for (final item in payload)
        if (asJsonMap(item).isNotEmpty)
          ProjectSummary.fromJson(asJsonMap(item)),
    ];
  }

  Future<ProjectBranches> listBranches(String projectId) async {
    final payload = await requestMap('project.branches.list', <String, Object?>{
      'projectId': projectId,
    });
    return ProjectBranches.fromJson(payload);
  }

  @override
  bool get supportsAgentTerminals =>
      runtimeCapabilities.contains(mobileAgentTerminalCapability);

  @override
  Future<MobileAgentTerminalCatalog> listAgentTerminalChoices() async {
    if (!supportsAgentTerminals) {
      throw UnsupportedError('Update the paired Host for Agent tabs.');
    }
    return MobileAgentTerminalCatalog.fromJson(
      await requestMap('mobile.agentTerminal.catalog'),
    );
  }

  @override
  Future<AgentProfileLaunchResult> openAgentTerminal({
    required String workspaceId,
    required MobileAgentTerminalChoice choice,
    required String clientMutationId,
  }) async {
    if (!supportsAgentTerminals) {
      throw UnsupportedError('Update the paired Host for Agent tabs.');
    }
    final response = await requestMap('mobile.agentTerminal.open', {
      'workspaceId': workspaceId,
      if (choice.kind == MobileAgentTerminalKind.installed)
        'agentId': choice.id
      else
        'profileId': choice.id,
      'clientMutationId': clientMutationId,
    });
    final tabId = response.requiredString('tabId');
    final agentType = response.requiredString('agentType');
    if (tabId.isEmpty || agentType.isEmpty || agentType != choice.agentType) {
      throw StateError('Host did not confirm the selected Agent tab.');
    }
    return AgentProfileLaunchResult(tabId: tabId, agentType: agentType);
  }

  @override
  bool get supportsAgentTerminalReceipts =>
      runtimeCapabilities.contains(mobileAgentTerminalReceiptCapability);

  @override
  Future<AgentProfileLaunchResult?> findAgentTerminalReceipt({
    required String workspaceId,
    required MobileAgentTerminalChoice choice,
    required String clientMutationId,
  }) async {
    if (!supportsAgentTerminalReceipts) {
      throw UnsupportedError(
        'Update the paired Host for Agent receipt recovery.',
      );
    }
    final response = await requestMap('mobile.agentTerminal.receipt', {
      'workspaceId': workspaceId,
      if (choice.kind == MobileAgentTerminalKind.installed)
        'agentId': choice.id
      else
        'profileId': choice.id,
      'clientMutationId': clientMutationId,
    }, const Duration(seconds: 8));
    if (response['status'] == 'unknown') return null;
    if (response['status'] != 'found') {
      throw const FormatException('Invalid Agent receipt status.');
    }
    final tabId = response.requiredString('tabId');
    final agentType = response.requiredString('agentType');
    if (tabId.isEmpty || agentType != choice.agentType) {
      throw StateError('Host did not confirm the selected Agent receipt.');
    }
    return AgentProfileLaunchResult(tabId: tabId, agentType: agentType);
  }

  Future<List<AgentProfileSummary>> listAgentProfiles() async {
    final payload = await requestMap('agentProfile.list');
    final items = payload['items'];
    if (items is! List) {
      return const <AgentProfileSummary>[];
    }
    return <AgentProfileSummary>[
      for (final item in items)
        if (item is Map)
          AgentProfileSummary.fromJson(Map<String, Object?>.from(item)),
    ];
  }

  Future<GeneratedWorkspaceIdentity> generateWorkspaceIdentity({
    required String operationId,
    required String projectId,
    required String prompt,
  }) async {
    final payload = await requestMap(
      'aiText.workspaceIdentity.generate',
      <String, Object?>{
        'operationId': operationId,
        'projectId': projectId,
        'prompt': prompt,
      },
      const Duration(minutes: 11),
    );
    return GeneratedWorkspaceIdentity(
      workspaceName: payload.requiredString('workspaceName'),
      branchName: payload.requiredString('branchName'),
    );
  }

  Future<void> cancelWorkspaceIdentity(String operationId) async {
    await request('aiText.cancel', <String, Object?>{
      'operationId': operationId,
    });
  }

  Future<Map<String, Object?>> processSpeechMessage({
    required String operationId,
    required String text,
    required String mode,
    String? workspaceId,
    String? tabId,
  }) async {
    if (!supportsSpeechMessageProcessing) {
      throw UnsupportedError(
        'Update Alera on the paired host to process speech messages.',
      );
    }
    return requestMap('aiText.speechMessage.generate', <String, Object?>{
      'operationId': operationId,
      'text': text,
      'mode': mode,
      'workspaceId': ?workspaceId,
      'tabId': ?tabId,
    }, const Duration(minutes: 3));
  }

  Future<PromptImageUploadResult> uploadPromptImage({
    required String format,
    required int sizeBytes,
    required Stream<List<int>> Function() openRead,
  }) async {
    if (!supportsPromptImageUpload) {
      throw UnsupportedError(
        'Update Alera on this host to add images to a prompt.',
      );
    }
    if (sizeBytes <= 0) {
      throw StateError('The selected image is empty.');
    }
    if (sizeBytes > maxPromptImageBytes) {
      throw StateError('The selected image is larger than the 18 MiB limit.');
    }

    String? uploadId;
    try {
      final started = await requestMap(
        'mobile.promptImage.start',
        <String, Object?>{'format': format, 'sizeBytes': sizeBytes},
      );
      uploadId = started.requiredString('uploadId');
      var offset = 0;
      await for (final bytes in openRead()) {
        for (var start = 0; start < bytes.length;) {
          final end = start + maxPromptImageChunkBytes < bytes.length
              ? start + maxPromptImageChunkBytes
              : bytes.length;
          final chunk = bytes.sublist(start, end);
          final response = await requestMap(
            'mobile.promptImage.chunk',
            <String, Object?>{
              'uploadId': uploadId,
              'offset': offset,
              'dataBase64': base64Encode(chunk),
            },
          );
          final nextOffset = response['nextOffset'];
          final expectedOffset = offset + chunk.length;
          if (nextOffset is! int || nextOffset != expectedOffset) {
            throw StateError(
              'The host returned an invalid image upload offset.',
            );
          }
          offset = nextOffset;
          start = end;
        }
      }
      if (offset != sizeBytes) {
        throw StateError('The selected image could not be read completely.');
      }
      final completed = await requestMap(
        'mobile.promptImage.complete',
        <String, Object?>{'uploadId': uploadId},
      );
      return PromptImageUploadResult.fromJson(completed);
    } on Object {
      final failedUploadId = uploadId;
      if (failedUploadId != null) {
        try {
          await request('mobile.promptImage.cancel', <String, Object?>{
            'uploadId': failedUploadId,
          });
        } on Object catch (cancelError, cancelStackTrace) {
          // The original upload error is more useful to the user, but a failed
          // cleanup must remain visible in diagnostics instead of disappearing.
          Logger('MobileRuntimeWorkspaceClient').warning(
            'could not cancel failed prompt image upload',
            cancelError,
            cancelStackTrace,
          );
        }
      }
      rethrow;
    }
  }

  Future<AgentProfileLaunchResult> launchAgentProfile({
    required String workspaceId,
    required String profileId,
    required String prompt,
    required String clientMutationId,
  }) async {
    final requestType = supportsIdempotentAgentProfileLaunch
        ? 'agentProfile.launchIdempotent'
        : 'agentProfile.launch';
    final payload = await requestMap(requestType, <String, Object?>{
      'workspaceId': workspaceId,
      'profileId': profileId,
      'prompt': prompt,
      // An older host ignores this additive field. It receives the legacy
      // verb only when the current connection did not negotiate idempotency.
      'clientMutationId': clientMutationId,
    });
    final tab = payload.mapValue('tab');
    return AgentProfileLaunchResult(
      tabId: tab.requiredString('id'),
      agentType: payload.requiredString('agentType'),
    );
  }

  Future<List<WorkspaceSummary>> listWorkspaces() async {
    final payload = await requestList('workspace.listAll');
    return <WorkspaceSummary>[
      for (final item in payload)
        if (asJsonMap(item).isNotEmpty)
          WorkspaceSummary.fromJson(asJsonMap(item)),
    ];
  }
}
