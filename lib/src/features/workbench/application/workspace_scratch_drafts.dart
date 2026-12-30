import 'dart:async';

import 'package:alera/src/features/workbench/application/untitled_draft_store.dart';
import 'package:alera/src/features/workbench/application/workbench_repository.dart';

/// Moves the existing app-local draft into Host storage on first successful
/// access, then uses Host revisions for every later write.
final class WorkspaceScratchDrafts {
  WorkspaceScratchDrafts({
    required this.workspaceId,
    required UntitledDraftStore local,
    required WorkbenchSharedScratchRepository? shared,
  }) : _local = local,
       _shared = shared;

  final String workspaceId;
  final UntitledDraftStore _local;
  final WorkbenchSharedScratchRepository? _shared;
  final Map<String, int> _revisions = <String, int>{};
  final Set<String> _sharedTabs = <String>{};
  final Map<String, String> _lastWritten = <String, String>{};
  final Map<String, String> _pendingWrites = <String, String>{};

  Future<String?> read(String tabId) async {
    final shared = _shared;
    bool supported;
    try {
      supported = shared != null && await shared.supportsSharedScratch();
    } catch (_) {
      return _local.read(tabId);
    }
    if (!supported || shared == null) {
      return _local.read(tabId);
    }
    final remote = await shared.readWorkspaceScratch(
      workspaceId: workspaceId,
      tabId: tabId,
    );
    if (remote == null) return _local.read(tabId);
    final local = await _local.read(tabId);
    if (remote.revision == 0 && local != null) {
      final migrated = await shared.compareAndSetWorkspaceScratch(
        workspaceId: workspaceId,
        tabId: tabId,
        expectedRevision: 0,
        content: local,
      );
      final readback = await shared.readWorkspaceScratch(
        workspaceId: workspaceId,
        tabId: tabId,
      );
      if (readback == null ||
          readback.revision != migrated.revision ||
          readback.content != local) {
        throw StateError('Host did not confirm the migrated scratch draft.');
      }
      await _local.removeLocalCopy(tabId);
      _revisions[tabId] = readback.revision;
      _sharedTabs.add(tabId);
      _lastWritten[tabId] = readback.content;
      return readback.content;
    }
    if (local != null && local != remote.content) {
      throw StateError(
        'The local recovery copy differs from the Host scratch. Both copies were preserved.',
      );
    }
    if (local != null) await _local.removeLocalCopy(tabId);
    _revisions[tabId] = remote.revision;
    _sharedTabs.add(tabId);
    if (local != null && local == remote.content) _lastWritten[tabId] = remote.content;
    return remote.content;
  }

  Future<void> write(String tabId, String content) async {
    final shared = _shared;
    if (shared == null || !_sharedTabs.contains(tabId)) {
      await _local.write(tabId, content);
      return;
    }
    bool supported;
    try {
      supported = await shared.supportsSharedScratch();
    } catch (_) {
      await _local.write(tabId, content);
      rethrow;
    }
    if (!supported) {
      await _local.write(tabId, content);
      return;
    }
    final expectedRevision = _revisions[tabId];
    if (expectedRevision == null) {
      await _local.write(tabId, content);
      throw StateError('Scratch revision is unknown; refresh before saving.');
    }
    _pendingWrites[tabId] = content;
    try {
      final saved = await shared.compareAndSetWorkspaceScratch(
        workspaceId: workspaceId,
        tabId: tabId,
        expectedRevision: expectedRevision,
        content: content,
      );
      _revisions[tabId] = saved.revision;
      _lastWritten[tabId] = saved.content;
    } catch (_) {
      await _local.write(tabId, content);
      rethrow;
    } finally {
      if (_pendingWrites[tabId] == content) _pendingWrites.remove(tabId);
    }
  }

  Stream<WorkspaceScratchDocument?> watch(String tabId) {
    final shared = _shared;
    if (shared == null || !_sharedTabs.contains(tabId)) {
      return const Stream<WorkspaceScratchDocument?>.empty();
    }
    return shared.watchWorkspaceScratch(
      workspaceId: workspaceId,
      tabId: tabId,
    );
  }

  void acceptRemote(WorkspaceScratchDocument document) {
    if (document.workspaceId == workspaceId && _sharedTabs.contains(document.tabId)) {
      _revisions[document.tabId] = document.revision;
    }
  }

  bool isConfirmedLocalWrite(WorkspaceScratchDocument document) {
    return document.workspaceId == workspaceId &&
        _sharedTabs.contains(document.tabId) &&
        (_lastWritten[document.tabId] == document.content ||
            _pendingWrites[document.tabId] == document.content);
  }

  Future<void> delete(String tabId) => _local.delete(tabId);
}
