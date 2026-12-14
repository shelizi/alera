part of 'workbench_controller.dart';

/// Opening tabs: every entry point that adds a tab to a workspace.
///
/// Split out of `workbench_controller_tabs.dart`, which keeps the lifecycle of
/// tabs that already exist: closing, renaming, moving and splitting.
mixin _WorkbenchControllerTabOpening
    on _$WorkbenchController, _WorkbenchControllerInternals {
  Future<WorkspaceTabRecord> createUntitledEditorTab(
    Workspace workspace, {
    String? targetGroupId,
  }) => _tabLayoutOwner.createUntitledEditorTab(
    workspace,
    targetGroupId: targetGroupId,
  );

  Future<WorkspaceTabRecord> createTerminalTab(
    Workspace workspace, {
    String? targetGroupId,
    String? title,
    String? initialCommand,
    Map<String, Object?>? initialManagedAgentLaunch,
    bool spawnOnCreate = false,
    bool initialCommandOnce = false,
    bool autoCloseOnSuccess = false,
  }) => _tabLayoutOwner.createTerminalTab(
    workspace,
    targetGroupId: targetGroupId,
    title: title,
    initialCommand: initialCommand,
    initialManagedAgentLaunch: initialManagedAgentLaunch,
    spawnOnCreate: spawnOnCreate,
    initialCommandOnce: initialCommandOnce,
    autoCloseOnSuccess: autoCloseOnSuccess,
  );

  /// A terminal tab that launches a locally installed agent CLI. The command
  /// stays on the record so a transparent PTY remint re-enters the agent,
  /// which is what keeps the tab's agent identity across host restarts.
  Future<WorkspaceTabRecord> createAgentTab(
    Workspace workspace, {
    required AgentType agentType,
    String? targetGroupId,
    String? executablePath,
  }) async {
    String? newAgyAccountId;
    if (agentType.key == 'agy' || agentType.key == 'antigravity') {
      // Settings load asynchronously on startup. Never mistake the temporary
      // default value for the user's persisted Google-account selection.
      final selected = await _selectedAgyAccountIdForHost(workspace.hostId);
      if (selected != 'default') {
        if (!await _hasVerifiedAgySshRoute(workspace.hostId, selected)) {
          final message =
              'Google account "$selected" has no verified SSH user binding, '
              'or the Runtime Host cannot route it safely. '
              'No Agent was started and Default was not used.';
          state = state.copyWith(error: message);
          throw StateError(message);
        }
        newAgyAccountId = selected;
      }
    }
    return await _tabLayoutOwner.createAgentTab(
      workspace,
      agentType: agentType,
      targetGroupId: targetGroupId,
      executablePath: executablePath,
      agyAccountId: newAgyAccountId,
    );
  }

  Future<WorkspaceTabRecord> openMermanPreviewTab({
    required Workspace workspace,
    required String relativePath,
    String? targetGroupId,
    bool beside = false,
    String? originTabId,
  }) => _tabLayoutOwner.openMermanPreviewTab(
    workspace: workspace,
    relativePath: relativePath,
    targetGroupId: targetGroupId,
    beside: beside,
    originTabId: originTabId,
  );

  /// The main-area commit graph tab for a workspace's source-control scope.
  Future<WorkspaceTabRecord> openGitHistoryTab({
    required Workspace workspace,
    String? gitDiffRoot,
    String? filePath,
    String? targetGroupId,
  }) => _tabLayoutOwner.openGitHistoryTab(
    workspace: workspace,
    gitDiffRoot: gitDiffRoot,
    filePath: filePath,
    targetGroupId: targetGroupId,
  );

  /// Persists the commit-graph branch perspective.
  Future<void> setGitHistoryAllBranches({
    required String tabId,
    required bool allBranches,
    bool favoritesOnly = false,
    String? selectedRef,
  }) => _tabLayoutOwner.setGitHistoryAllBranches(
    tabId: tabId,
    allBranches: allBranches,
    favoritesOnly: favoritesOnly,
    selectedRef: selectedRef,
  );

  Future<void> setGitHistoryMergedBranchFilter({
    required String tabId,
    required WorkspaceGitHistoryMergedBranchVisibility visibility,
    String? mergedIntoRef,
  }) => _tabLayoutOwner.setGitHistoryMergedBranchFilter(
    tabId: tabId,
    visibility: visibility,
    mergedIntoRef: mergedIntoRef,
  );
}
