part of 'workspace_tab_service.dart';

/// Tabs that show an HTML file of the workspace or an address.
extension WorkspaceTabWebPreview on WorkspaceTabService {
  /// Shows the tab that already has [target] instead of a second one.
  Future<WorkspaceTabRecord> openOrCreateWebPreviewTab({
    required String workspaceId,
    required WebPreviewTarget target,
  }) async {
    for (final tab in await _repository.listWorkspaceTabs(workspaceId)) {
      if (tab.webPreviewTarget == target) return tab;
    }
    final now = _now();
    final tab = WorkspaceTabRecord(
      id: _uuid.v4(),
      workspaceId: workspaceId,
      kind: .webPreview,
      title: target.title,
      createdAt: now,
      updatedAt: now,
      payload: target.payload,
    );
    await _repository.upsertWorkspaceTab(tab);
    return tab;
  }

  /// Another address in the same tab. A name the user gave the tab stays.
  Future<WorkspaceTabRecord> retargetWebPreviewTab({
    required String tabId,
    required WebPreviewTarget target,
  }) async {
    final tab = await _repository.findWorkspaceTabById(tabId);
    if (tab == null || tab.kind != WorkspaceTabKind.webPreview) {
      throw StateError('Preview tab not found: $tabId');
    }
    if (tab.webPreviewTarget == target) return tab;
    final next = _webPreviewWith(tab, target);
    await _repository.upsertWorkspaceTab(next);
    return next;
  }

  WorkspaceTabRecord _webPreviewWith(
    WorkspaceTabRecord tab,
    WebPreviewTarget target,
  ) => tab.copyWith(
    title: tab.hasManualTitle ? tab.title : target.title,
    updatedAt: _now(),
    payload: <String, Object?>{...tab.payload, ...target.payload},
  );

  /// Null when nothing of [tab] moved.
  WorkspaceTabRecord? _webPreviewAfterMove(
    WorkspaceTabRecord tab, {
    required String oldPath,
    required String newPath,
  }) {
    final target = tab.webPreviewTarget;
    if (target is! WebPreviewFile) return null;
    final path = _replacePathPrefix(
      path: target.path,
      oldPath: oldPath,
      newPath: newPath,
    );
    // A file that is no page any more keeps its tab, which then says so.
    final moved = path == null ? null : WebPreviewTarget.file(path);
    return moved == null || moved == target
        ? null
        : _webPreviewWith(tab, moved);
  }
}
