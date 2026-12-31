part of 'workbench_controller.dart';

/// Opening and pinning file-backed tabs, including shared preview replacement.
mixin _WorkbenchControllerFileTabs
    on _$WorkbenchController, _WorkbenchControllerInternals {
  Future<WorkspaceTabRecord> openEditorTab({
    required Workspace workspace,
    required String relativePath,
    String? targetGroupId,
    bool preview = false,
    bool forceNew = false,
  }) => _tabLayoutOwner.openEditorTab(
    workspace: workspace,
    relativePath: relativePath,
    targetGroupId: targetGroupId,
    preview: preview,
    forceNew: forceNew,
  );

  Future<WorkspaceTabRecord> openMarkdownViewerTab({
    required Workspace workspace,
    required String relativePath,
    String? fragment,
    String? targetGroupId,
    bool preview = false,
  }) => _tabLayoutOwner.openMarkdownViewerTab(
    workspace: workspace,
    relativePath: relativePath,
    fragment: fragment,
    targetGroupId: targetGroupId,
    preview: preview,
  );

  Future<WorkspaceTabRecord> openPdfTab({
    required Workspace workspace,
    required String relativePath,
    String? targetGroupId,
    bool preview = false,
  }) => _tabLayoutOwner.openPdfTab(
    workspace: workspace,
    relativePath: relativePath,
    targetGroupId: targetGroupId,
    preview: preview,
  );

  Future<WorkspaceTabRecord> openFileTab({
    required Workspace workspace,
    required String relativePath,
    String? targetGroupId,
    bool preview = false,
  }) => _tabLayoutOwner.openFileTab(
    workspace: workspace,
    relativePath: relativePath,
    targetGroupId: targetGroupId,
    preview: preview,
  );

  Future<WorkspaceTabRecord> openWebPreviewTab({
    required Workspace workspace,
    required WebPreviewTarget target,
    String? targetGroupId,
  }) => _tabLayoutOwner.openWebPreviewTab(
    workspace: workspace,
    target: target,
    targetGroupId: targetGroupId,
  );

  Future<WorkspaceTabRecord> retargetWebPreviewTab({
    required String tabId,
    required WebPreviewTarget target,
  }) => _tabLayoutOwner.retargetWebPreviewTab(tabId: tabId, target: target);

  Future<WorkspaceTabRecord> openExternalFileTab({
    required Workspace workspace,
    required String absolutePath,
    String? targetGroupId,
  }) => _tabLayoutOwner.openExternalFileTab(
    workspace: workspace,
    absolutePath: absolutePath,
    targetGroupId: targetGroupId,
  );

  Future<WorkspaceTabRecord> openFileTabBeside({
    required Workspace workspace,
    required String relativePath,
    bool preview = false,
    String? originTabId,
  }) => _tabLayoutOwner.openFileTabBeside(
    workspace: workspace,
    relativePath: relativePath,
    preview: preview,
    originTabId: originTabId,
  );

  Future<WorkspaceTabRecord> openMarkdownViewerTabBeside({
    required Workspace workspace,
    required String relativePath,
    String? fragment,
    String? originTabId,
    bool preview = false,
  }) => _tabLayoutOwner.openMarkdownViewerTabBeside(
    workspace: workspace,
    relativePath: relativePath,
    fragment: fragment,
    originTabId: originTabId,
    preview: preview,
  );

  Future<WorkspaceTabRecord> openEditorTabBeside({
    required Workspace workspace,
    required String relativePath,
    bool preview = false,
    String? originTabId,
  }) => _tabLayoutOwner.openEditorTabBeside(
    workspace: workspace,
    relativePath: relativePath,
    preview: preview,
    originTabId: originTabId,
  );

  Future<WorkspaceTabRecord> openGitDiffTab({
    required Workspace workspace,
    String? relativePath,
    GitChangeArea? area,
    required WorkspaceGitDiffScope scope,
    String? gitDiffRoot,
    String? targetGroupId,
    bool preview = false,
    bool beside = false,
    String? originTabId,
  }) => _tabLayoutOwner.openGitDiffTab(
    workspace: workspace,
    relativePath: relativePath,
    area: area,
    scope: scope,
    gitDiffRoot: gitDiffRoot,
    targetGroupId: targetGroupId,
    preview: preview,
    beside: beside,
    originTabId: originTabId,
  );

  Future<WorkspaceTabRecord> openGitFileRevisionDiffTab({
    required Workspace workspace,
    required String relativePath,
    String? gitDiffRoot,
    required String revisionOid,
    required String compareRef,
    String? subject,
    String? targetGroupId,
    bool preview = false,
  }) => _tabLayoutOwner.openGitFileRevisionDiffTab(
    workspace: workspace,
    relativePath: relativePath,
    gitDiffRoot: gitDiffRoot,
    revisionOid: revisionOid,
    compareRef: compareRef,
    subject: subject,
    targetGroupId: targetGroupId,
    preview: preview,
  );

  Future<WorkspaceTabRecord> openGitBranchCompareTab({
    required Workspace workspace,
    String? gitDiffRoot,
    required String baseRef,
    required String headRef,
    required String headOid,
    required String mergeBaseOid,
    String? targetGroupId,
  }) => _tabLayoutOwner.openGitBranchCompareTab(
    workspace: workspace,
    gitDiffRoot: gitDiffRoot,
    baseRef: baseRef,
    headRef: headRef,
    headOid: headOid,
    mergeBaseOid: mergeBaseOid,
    targetGroupId: targetGroupId,
  );

  Future<WorkspaceTabRecord> updateGitBranchCompareSnapshot({
    required String tabId,
    required String headOid,
    required String mergeBaseOid,
  }) => _tabLayoutOwner.updateGitBranchCompareSnapshot(
    tabId: tabId,
    headOid: headOid,
    mergeBaseOid: mergeBaseOid,
  );

  Future<WorkspaceTabRecord> openGitCommitDiffTab({
    required Workspace workspace,
    String? relativePath,
    String? oldPath,
    required WorkspaceGitDiffScope scope,
    String? gitDiffRoot,
    required String commitOid,
    String? parentOid,
    required String compareRef,
    String? subject,
    String? message,
    String? targetGroupId,
    bool preview = false,
    bool beside = false,
    String? originTabId,
  }) => _tabLayoutOwner.openGitCommitDiffTab(
    workspace: workspace,
    relativePath: relativePath,
    oldPath: oldPath,
    scope: scope,
    gitDiffRoot: gitDiffRoot,
    commitOid: commitOid,
    parentOid: parentOid,
    compareRef: compareRef,
    subject: subject,
    message: message,
    targetGroupId: targetGroupId,
    preview: preview,
    beside: beside,
    originTabId: originTabId,
  );

  Future<WorkspaceTabRecord> keepPreviewTab(String tabId) =>
      _tabLayoutOwner.keepPreviewTab(tabId);
}
