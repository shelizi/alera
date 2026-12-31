import 'dart:async';

import 'package:alera/src/features/workbench/application/workbench_repository.dart';
import 'package:alera/src/features/workbench/application/workbench_tab_close_store.dart';
import 'package:alera/src/features/workbench/application/workbench_workspace_selection_hydrator.dart';
import 'package:alera/src/features/workbench/application/workspace_file_preview_kind.dart';
import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/shared/infra/files/path_identity.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:path/path.dart' as p;
import 'package:uuid/uuid.dart';

part 'workspace_tab_path_moves.dart';
part 'workspace_tab_file_opening.dart';
part 'workspace_tab_git_opening.dart';
part 'workspace_tab_web_preview.dart';

class WorkspaceTabService._(
  final WorkbenchRepository _repository,
  final Uuid _uuid,
  final DateTime Function() _now,
) implements
    WorkbenchTabCloseStore,
    WorkbenchScopedTabCloseStore,
    WorkbenchObservedTabCloseStore,
    WorkbenchViewBoundObservedTabCloseStore,
    WorkbenchWorkspaceSelectionTabStore {
  factory({
    required WorkbenchRepository repository,
    Uuid? uuid,
    DateTime Function()? now,
  }) {
    return WorkspaceTabService._(
      repository,
      uuid ?? const Uuid(),
      now ?? _defaultNow,
    );
  }

  static DateTime _defaultNow() => DateTime.now().toUtc();

  final Map<String, Future<void>> _gitHistoryPreferenceTails = {};

  // Both history preference updates read the latest whole tab payload.
  // Serialize updates for that tab without blocking unrelated tabs.
  Future<WorkspaceTabRecord?> _updateGitHistoryPreferences(
    String tabId,
    Map<String, Object?> changes,
  ) async {
    final previous = _gitHistoryPreferenceTails[tabId];
    final gate = Completer<void>();
    final tail = gate.future;
    _gitHistoryPreferenceTails[tabId] = tail;
    if (previous != null) await previous;
    try {
      final tab = await _repository.findWorkspaceTabById(tabId);
      if (tab == null || tab.kind != WorkspaceTabKind.gitHistory) return null;
      return await _repository.upsertWorkspaceTab(
        tab.copyWith(
          updatedAt: _now(),
          payload: <String, Object?>{...tab.payload, ...changes},
        ),
      );
    } finally {
      gate.complete();
      if (identical(_gitHistoryPreferenceTails[tabId], tail)) {
        _gitHistoryPreferenceTails.remove(tabId);
      }
    }
  }

  @override
  Future<List<WorkspaceTabRecord>> listTabs(String workspaceId) {
    return _repository.listWorkspaceTabs(workspaceId);
  }

  @override
  Future<WorkspaceTabRecord> ensureInitialTerminalTab(
    String workspaceId,
  ) async {
    final tabs = await _repository.listWorkspaceTabs(workspaceId);
    if (tabs.isNotEmpty) {
      return tabs.first;
    }
    return createTerminalTab(workspaceId);
  }

  /// Creates a terminal tab.
  ///
  /// A [title] also pins the tab against runtime OSC retitling, because a
  /// caller that named the tab meant that name. [initialCommand] is written
  /// into the shell once it starts; with [spawnOnCreate] the host starts the
  /// PTY immediately instead of waiting for the tab to become visible, and with
  /// [initialCommandOnce] the command is dropped from the record after the
  /// first delivery so a later PTY starts a clean shell.
  Future<WorkspaceTabRecord> createTerminalTab(
    String workspaceId, {
    String? title,
    String? initialCommand,
    Map<String, Object?>? initialManagedAgentLaunch,
    bool spawnOnCreate = false,
    bool initialCommandOnce = false,
    bool autoCloseOnSuccess = false,
    String? agentType,
    String? agyAccountId,
  }) async {
    final trimmedTitle = title?.trim();
    // Named Agent/Setup tabs already know their title. Only the default
    // numbered Terminal needs a Host inventory read for its next ordinal.
    final existing = trimmedTitle == null || trimmedTitle.isEmpty
        ? await _repository.listWorkspaceTabs(workspaceId)
        : const <WorkspaceTabRecord>[];
    final tabId = _uuid.v4();
    final trimmedCommand = initialCommand?.trim();
    final tab = WorkspaceTabRecord(
      id: tabId,
      workspaceId: workspaceId,
      title: trimmedTitle == null || trimmedTitle.isEmpty
          ? 'Terminal ${_nextOrdinal(existing)}'
          : trimmedTitle,
      createdAt: _now(),
      updatedAt: _now(),
      payload: <String, Object?>{
        workspaceTabTerminalSessionIdPayloadKey: tabId,
        if (trimmedTitle != null && trimmedTitle.isNotEmpty)
          workspaceTabManualTitlePayloadKey: true,
        if (trimmedCommand != null && trimmedCommand.isNotEmpty) ...{
          workspaceTabInitialCommandPayloadKey: trimmedCommand,
          if (initialCommandOnce)
            workspaceTabInitialCommandOncePayloadKey: true,
        },
        if (initialManagedAgentLaunch != null)
          workspaceTabInitialManagedAgentLaunchPayloadKey:
              Map<String, Object?>.unmodifiable(initialManagedAgentLaunch),
        if (spawnOnCreate) workspaceTabSpawnOnCreatePayloadKey: true,
        if (agentType != null) 'agentType': agentType,
        if (agyAccountId != null && agyAccountId != 'default')
          'agyAccountId': agyAccountId,
        if (autoCloseOnSuccess) workspaceTabAutoCloseOnSuccessPayloadKey: true,
      },
    );
    await _repository.upsertWorkspaceTab(tab);
    return tab;
  }

  /// Creates a durable tab record before the draft has a file path.
  Future<WorkspaceTabRecord> createUntitledEditorTab(String workspaceId) async {
    final tabs = await _repository.listWorkspaceTabs(workspaceId);
    final used = <int>{};
    for (final tab in tabs) {
      if (!tab.isUntitled) continue;
      final match = RegExp(r'^Untitled (\d+)$').firstMatch(tab.title);
      if (match != null) used.add(int.parse(match.group(1)!));
    }
    var ordinal = 1;
    while (used.contains(ordinal)) ordinal += 1;
    final tab = WorkspaceTabRecord(
      id: _uuid.v4(),
      workspaceId: workspaceId,
      kind: .editor,
      title: 'Untitled $ordinal',
      createdAt: _now(),
      updatedAt: _now(),
      payload: const <String, Object?>{workspaceTabUntitledPayloadKey: true},
    );
    await _repository.upsertWorkspaceTab(tab);
    return tab;
  }

  /// Preserve the existing tab ID and layout when assigning its first path.
  Future<WorkspaceTabRecord> finishUntitledEditorTab({
    required String tabId,
    required String title,
    String? relativePath,
    String? externalPath,
  }) async {
    if ((relativePath == null) == (externalPath == null)) {
      throw ArgumentError('Exactly one saved file path is required');
    }
    final tab = await _repository.findWorkspaceTabById(tabId);
    if (tab == null || !tab.isUntitled) {
      throw StateError('Untitled editor tab not found: $tabId');
    }
    final payload = Map<String, Object?>.of(tab.payload)
      ..remove(workspaceTabUntitledPayloadKey)
      ..remove(workspaceTabFilePathPayloadKey)
      ..remove(workspaceTabExternalFilePathPayloadKey);
    if (relativePath != null) {
      payload[workspaceTabFilePathPayloadKey] = _normalizeRelativePath(
        relativePath,
      );
    } else {
      payload[workspaceTabExternalFilePathPayloadKey] = externalPath!;
    }
    return _repository.upsertWorkspaceTab(
      tab.copyWith(title: title, updatedAt: _now(), payload: payload),
    );
  }

  Future<WorkspaceTabRecord> openOrCreateMermanPreviewTab({
    required String workspaceId,
    required String relativePath,
    Set<String>? reuseTabIds,
  }) async {
    final normalizedPath = _normalizeRelativePath(relativePath);
    final existing = await _repository.listWorkspaceTabs(workspaceId);
    for (final tab in existing) {
      if ((reuseTabIds == null || reuseTabIds.contains(tab.id)) &&
          tab.kind == WorkspaceTabKind.editor &&
          tab.isMermanPreview &&
          tab.payload[workspaceTabFilePathPayloadKey] == normalizedPath) {
        return tab;
      }
    }
    final tab = WorkspaceTabRecord(
      id: _uuid.v4(),
      workspaceId: workspaceId,
      kind: .editor,
      title: _previewTitleForPath(normalizedPath),
      createdAt: _now(),
      updatedAt: _now(),
      payload: <String, Object?>{
        workspaceTabFilePathPayloadKey: normalizedPath,
        workspaceTabFileRolePayloadKey: workspaceTabFileRoleMermanPreview,
      },
    );
    await _repository.upsertWorkspaceTab(tab);
    return tab;
  }

  @override
  Future<void> closeTab(String tabId) {
    return _repository.removeWorkspaceTab(tabId);
  }

  @override
  Future<void> closeTabInWorkspace(String tabId, String workspaceId) {
    final repository = _repository;
    if (repository is WorkbenchScopedTabRemovalRepository) {
      return (repository as WorkbenchScopedTabRemovalRepository)
          .removeWorkspaceTabForWorkspace(tabId, workspaceId);
    }
    return repository.removeWorkspaceTab(tabId);
  }

  @override
  Future<void> closeObservedTabInWorkspace(
    WorkspaceTabRecord observedTab,
    String expectedWorkspaceId,
  ) {
    if (observedTab.workspaceId != expectedWorkspaceId) {
      throw StateError('Tab close snapshot belongs to a different workspace.');
    }
    final repository = _repository;
    if (repository is WorkbenchObservedTabRemovalRepository) {
      return (repository as WorkbenchObservedTabRemovalRepository)
          .removeObservedWorkspaceTabForWorkspace(
            observedTab,
            expectedWorkspaceId,
          );
    }
    if (observedTab.kind == WorkspaceTabKind.terminal &&
        observedTab.payload['lastTerminalTabTransfer'] is Map) {
      throw StateError(
        'This repository cannot safely close a moved Terminal. '
        'Refresh it with a transfer-aware Host client.',
      );
    }
    return closeTabInWorkspace(observedTab.id, expectedWorkspaceId);
  }

  @override
  Future<void> closeObservedTabWithViewLease(
    WorkspaceTabRecord observedTab,
    String expectedWorkspaceId,
    String expectedViewLeaseId,
  ) {
    if (observedTab.workspaceId != expectedWorkspaceId ||
        observedTab.kind != WorkspaceTabKind.terminal ||
        observedTab.payload['lastTerminalTabTransfer'] is! Map ||
        expectedViewLeaseId.trim().isEmpty) {
      throw StateError(
        'Transferred Terminal close requires the observed Tab, workspace, receipt and current attached view lease.',
      );
    }
    final repository = _repository;
    if (repository is! WorkbenchViewBoundTabRemovalRepository) {
      throw StateError(
        'This repository cannot prove the last attached view of a transferred Terminal.',
      );
    }
    // WorkbenchRepository and the optional view-bound removal contract are
    // independent interface types. Narrow explicitly after checking rather
    // than invoking the extension on the base repository interface.
    return (repository as WorkbenchViewBoundTabRemovalRepository)
        .removeObservedWorkspaceTabWithViewLease(
          observedTab,
          expectedWorkspaceId,
          expectedViewLeaseId,
        );
  }

  Future<WorkspaceTabRecord> renameTab({
    required String tabId,
    required String title,
  }) async {
    final trimmedTitle = title.trim();
    if (trimmedTitle.isEmpty) {
      throw StateError('Tab title must not be empty');
    }
    final tab = await _repository.findWorkspaceTabById(tabId);
    if (tab == null) {
      throw StateError('Workspace tab not found: $tabId');
    }
    final next = tab.copyWith(
      title: trimmedTitle,
      updatedAt: _now(),
      payload: <String, Object?>{
        ...tab.payload,
        workspaceTabManualTitlePayloadKey: true,
        'agentTitleSource': 'manual',
      },
    );
    return _repository.upsertWorkspaceTab(next, manualRename: true);
  }

  Future<WorkspaceTabRecord> setTabPinned({
    required String tabId,
    required bool pinned,
  }) async {
    final tab = await _repository.findWorkspaceTabById(tabId);
    if (tab == null) {
      throw StateError('Workspace tab not found: $tabId');
    }
    if (_repository case WorkbenchTabPinRepository pinRepository) {
      return pinRepository.compareAndSetWorkspaceTabPinned(tab, pinned);
    }
    final payload = Map<String, Object?>.of(tab.payload);
    if (pinned) {
      payload[workspaceTabPinnedPayloadKey] = true;
      payload.remove(workspaceTabPreviewPayloadKey);
    } else {
      payload.remove(workspaceTabPinnedPayloadKey);
    }
    final next = tab.copyWith(updatedAt: _now(), payload: payload);
    await _repository.upsertWorkspaceTab(next);
    return next;
  }

  int _nextOrdinal(List<WorkspaceTabRecord> tabs) {
    final used = <int>{};
    for (final tab in tabs) {
      final match = RegExp(r'^Terminal (\d+)$').firstMatch(tab.title);
      if (match == null) {
        continue;
      }
      used.add(int.parse(match.group(1)!));
    }
    var ordinal = 1;
    while (used.contains(ordinal)) {
      ordinal += 1;
    }
    return ordinal;
  }

  String _normalizeRelativePath(String path) {
    final normalized = path
        .replaceAll('\\', '/')
        .split('/')
        .where((part) => part.trim().isNotEmpty && part != '.')
        .join('/');
    if (normalized.isEmpty || normalized.split('/').contains('..')) {
      throw StateError('File path must stay inside the workspace');
    }
    return normalized;
  }

  String _titleForPath(String path) {
    final parts = path.split('/');
    return parts.isEmpty ? path : parts.last;
  }

  String _previewTitleForPath(String path) {
    return '${_titleForPath(path)} preview';
  }

  WorkspaceTabKind _fileBackedKindForPath(String path) {
    if (isWorkspaceMarkdownFilePath(path)) {
      return WorkspaceTabKind.markdownViewer;
    }
    if (isWorkspacePdfFilePath(path)) {
      return WorkspaceTabKind.pdf;
    }
    return WorkspaceTabKind.editor;
  }
}
