part of 'workspace_tab_service.dart';

WorkspaceTabRecord? _previewTabToReplace(
  List<WorkspaceTabRecord> existing,
  String? replacePreviewTabId,
) {
  if (replacePreviewTabId == null) {
    return null;
  }
  for (final tab in existing) {
    if (tab.id == replacePreviewTabId && tab.isFilePreviewSlot) {
      return tab;
    }
  }
  return null;
}

/// Opening file-backed tabs, including one replaceable preview slot per open.
extension WorkspaceTabFileOpening on WorkspaceTabService {
  Future<WorkspaceTabRecord> openOrCreateEditorTab({
    required String workspaceId,
    required String relativePath,
    bool preview = false,
    bool forceNew = false,
    String? replacePreviewTabId,
    Set<String>? reuseTabIds,
  }) {
    return _openOrCreateFileTab(
      workspaceId: workspaceId,
      relativePath: relativePath,
      kind: .editor,
      preview: preview,
      forceNew: forceNew,
      replacePreviewTabId: replacePreviewTabId,
      reuseTabIds: reuseTabIds,
    );
  }

  Future<WorkspaceTabRecord> openOrCreatePdfTab({
    required String workspaceId,
    required String relativePath,
    bool preview = false,
    String? replacePreviewTabId,
    Set<String>? reuseTabIds,
  }) {
    return _openOrCreateFileTab(
      workspaceId: workspaceId,
      relativePath: relativePath,
      kind: .pdf,
      preview: preview,
      replacePreviewTabId: replacePreviewTabId,
      reuseTabIds: reuseTabIds,
    );
  }

  /// A file from outside the project that the user opened by hand. Text, also
  /// Markdown, opens in the editor, since only that saves to the file itself.
  Future<WorkspaceTabRecord> openOrCreateExternalFileTab({
    required String workspaceId,
    required String absolutePath,
  }) async {
    if (!p.isAbsolute(absolutePath) || absolutePath.contains('\u0000')) {
      throw StateError('An outside file needs its full path');
    }
    for (final tab in await _repository.listWorkspaceTabs(workspaceId)) {
      final open = tab.externalFilePath;
      if (open != null && isSamePath(open, absolutePath)) return tab;
    }
    final now = _now();
    final tab = WorkspaceTabRecord(
      id: _uuid.v4(),
      workspaceId: workspaceId,
      kind: isWorkspacePdfFilePath(absolutePath) ? .pdf : .editor,
      title: p.basename(absolutePath),
      createdAt: now,
      updatedAt: now,
      payload: <String, Object?>{
        workspaceTabExternalFilePathPayloadKey: absolutePath,
        workspaceTabPrivateFilePayloadKey: true,
      },
    );
    await _repository.upsertWorkspaceTab(tab);
    return tab;
  }

  Future<WorkspaceTabRecord> openOrCreateMarkdownViewerTab({
    required String workspaceId,
    required String relativePath,
    String? fragment,
    bool preview = false,
    String? replacePreviewTabId,
    Set<String>? reuseTabIds,
  }) async {
    final normalizedPath = _normalizeRelativePath(relativePath);
    if (!isWorkspaceMarkdownFilePath(normalizedPath)) {
      throw StateError('Markdown viewer tabs require a .md file');
    }
    final tab = await _openOrCreateFileTab(
      workspaceId: workspaceId,
      relativePath: normalizedPath,
      kind: .markdownViewer,
      preview: preview,
      replacePreviewTabId: replacePreviewTabId,
      reuseTabIds: reuseTabIds,
    );
    final normalizedFragment = fragment?.trim();
    final nextFragment =
        normalizedFragment == null || normalizedFragment.isEmpty
        ? null
        : normalizedFragment;
    if (tab.markdownFragment == nextFragment) return tab;
    final payload = Map<String, Object?>.of(tab.payload);
    if (nextFragment == null) {
      payload.remove(workspaceTabMarkdownFragmentPayloadKey);
    } else {
      payload[workspaceTabMarkdownFragmentPayloadKey] = nextFragment;
    }
    final next = tab.copyWith(updatedAt: _now(), payload: payload);
    await _repository.upsertWorkspaceTab(next);
    return next;
  }

  Future<WorkspaceTabRecord> keepPreviewTab(String tabId) async {
    final tab = await _repository.findWorkspaceTabById(tabId);
    if (tab == null) {
      throw StateError('Workspace tab not found: $tabId');
    }
    if (!tab.isPreview) {
      return tab;
    }
    final payload = Map<String, Object?>.of(tab.payload)
      ..remove(workspaceTabPreviewPayloadKey);
    final next = tab.copyWith(updatedAt: _now(), payload: payload);
    await _repository.upsertWorkspaceTab(next);
    return next;
  }

  Future<WorkspaceTabRecord> _openOrCreateFileTab({
    required String workspaceId,
    required String relativePath,
    required WorkspaceTabKind kind,
    bool preview = false,
    bool forceNew = false,
    String? replacePreviewTabId,
    Set<String>? reuseTabIds,
  }) async {
    final normalizedPath = _normalizeRelativePath(relativePath);
    final existing = await _repository.listWorkspaceTabs(workspaceId);
    for (final tab in forceNew ? const <WorkspaceTabRecord>[] : existing) {
      if (reuseTabIds != null && !reuseTabIds.contains(tab.id)) {
        continue;
      }
      if (tab.isMermanPreview ||
          tab.payload[workspaceTabFilePathPayloadKey] != normalizedPath) {
        continue;
      }
      if (tab.kind == kind) {
        if (!preview && tab.isPreview) {
          return keepPreviewTab(tab.id);
        }
        return tab;
      }
      if (!_canRetargetFileBackedTab(from: tab.kind, to: kind)) {
        continue;
      }
      final payload = <String, Object?>{
        ...tab.payload,
        workspaceTabFilePathPayloadKey: normalizedPath,
      };
      if (preview) {
        payload[workspaceTabPreviewPayloadKey] = true;
      } else {
        payload.remove(workspaceTabPreviewPayloadKey);
      }
      final next = tab.copyWith(
        kind: kind,
        updatedAt: _now(),
        payload: payload,
      );
      await _repository.upsertWorkspaceTab(next);
      return next;
    }
    if (preview) {
      final replace = _previewTabToReplace(
        existing,
        reuseTabIds == null || reuseTabIds.contains(replacePreviewTabId)
            ? replacePreviewTabId
            : null,
      );
      if (replace != null) {
        final next = replace.copyWith(
          kind: kind,
          title: _titleForPath(normalizedPath),
          updatedAt: _now(),
          payload: <String, Object?>{
            workspaceTabFilePathPayloadKey: normalizedPath,
            workspaceTabPreviewPayloadKey: true,
          },
        );
        await _repository.upsertWorkspaceTab(next);
        return next;
      }
    }
    final tab = WorkspaceTabRecord(
      id: _uuid.v4(),
      workspaceId: workspaceId,
      kind: kind,
      title: _titleForPath(normalizedPath),
      createdAt: _now(),
      updatedAt: _now(),
      payload: <String, Object?>{
        workspaceTabFilePathPayloadKey: normalizedPath,
        if (preview) workspaceTabPreviewPayloadKey: true,
      },
    );
    await _repository.upsertWorkspaceTab(tab);
    return tab;
  }

  bool _canRetargetFileBackedTab({
    required WorkspaceTabKind from,
    required WorkspaceTabKind to,
  }) {
    return switch ((from, to)) {
      (WorkspaceTabKind.editor, WorkspaceTabKind.pdf) ||
      (WorkspaceTabKind.pdf, WorkspaceTabKind.editor) => true,
      _ => false,
    };
  }
}
