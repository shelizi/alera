import 'dart:async';

import 'package:alera/src/features/workbench/application/untitled_draft_store.dart';
import 'package:alera/src/features/workbench/application/workbench_repository.dart';

/// Both versions remain available until the user resolves this scratch tab.
final class WorkspaceScratchConflict({
  required final String localContent,
  required final WorkspaceScratchDocument hostDocument,
});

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
  final Map<String, WorkspaceScratchDocument> _confirmed =
      <String, WorkspaceScratchDocument>{};
  final Map<String, WorkspaceScratchDocument> _lastWritten =
      <String, WorkspaceScratchDocument>{};
  final Map<String, ({int expectedRevision, String content})> _pendingWrites =
      <String, ({int expectedRevision, String content})>{};
  final Map<String, WorkspaceScratchConflict> _conflicts =
      <String, WorkspaceScratchConflict>{};
  final Map<String, Future<void>> _writeTails = <String, Future<void>>{};

  Future<String?> read(String tabId) async {
    final shared = _shared;
    if (shared == null) {
      return _local.read(tabId);
    }
    bool supported;
    try {
      supported = await shared.supportsSharedScratch();
    } catch (_) {
      return _local.read(tabId);
    }
    if (!supported) {
      return _local.read(tabId);
    }
    final remote = await shared.readWorkspaceScratch(
      workspaceId: workspaceId,
      tabId: tabId,
    );
    if (remote == null) return _local.read(tabId);
    final local = await _local.read(tabId);
    if (remote.revision == 0 && local != null) {
      try {
        await shared.compareAndSetWorkspaceScratch(
          workspaceId: workspaceId,
          tabId: tabId,
          expectedRevision: 0,
          content: local,
        );
      } catch (_) {
        final WorkspaceScratchDocument? latest;
        try {
          latest = await shared.readWorkspaceScratch(
            workspaceId: workspaceId,
            tabId: tabId,
          );
        } catch (_) {
          return local;
        }
        if (latest == null) return local;
        if (latest.content == local) {
          await _local.removeLocalCopy(tabId);
          _rememberConfirmed(tabId, latest);
          _lastWritten[tabId] = latest;
          _sharedTabs.add(tabId);
          return latest.content;
        }
        return _retainConflict(tabId, local, latest);
      }
      final readback = await shared.readWorkspaceScratch(
        workspaceId: workspaceId,
        tabId: tabId,
      );
      if (readback == null) return local;
      if (readback.content != local) {
        return _retainConflict(tabId, local, readback);
      }
      await _local.removeLocalCopy(tabId);
      _rememberConfirmed(tabId, readback);
      _lastWritten[tabId] = readback;
      _sharedTabs.add(tabId);
      return readback.content;
    }
    if (local != null && local != remote.content) {
      return _retainConflict(tabId, local, remote);
    }
    if (local != null) await _local.removeLocalCopy(tabId);
    _rememberConfirmed(tabId, remote);
    _sharedTabs.add(tabId);
    return remote.content;
  }

  Future<void> write(String tabId, String content) {
    final previous = _writeTails[tabId] ?? Future<void>.value();
    final next = previous
        .catchError((Object _) {})
        .then((_) => _writeNow(tabId, content));
    _writeTails[tabId] = next;
    return next.whenComplete(() {
      if (identical(_writeTails[tabId], next)) _writeTails.remove(tabId);
    });
  }

  Future<void> _writeNow(String tabId, String content) async {
    final conflict = _conflicts[tabId];
    if (conflict != null) {
      await _local.write(tabId, content);
      _conflicts[tabId] = WorkspaceScratchConflict(
        localContent: content,
        hostDocument: conflict.hostDocument,
      );
      return;
    }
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
    final pending = (expectedRevision: expectedRevision, content: content);
    _pendingWrites[tabId] = pending;
    try {
      final saved = await shared.compareAndSetWorkspaceScratch(
        workspaceId: workspaceId,
        tabId: tabId,
        expectedRevision: expectedRevision,
        content: content,
      );
      _rememberConfirmed(tabId, saved);
      _lastWritten[tabId] = saved;
      _conflicts.remove(tabId);
      await _local.removeLocalCopy(tabId);
    } catch (_) {
      await _local.write(tabId, content);
      try {
        final latest = await shared.readWorkspaceScratch(
          workspaceId: workspaceId,
          tabId: tabId,
        );
        if (latest != null) {
          _rememberConfirmed(tabId, latest);
          if (latest.content == content) {
            _conflicts.remove(tabId);
            await _local.removeLocalCopy(tabId);
            return;
          }
          if (latest.revision != expectedRevision) {
            _conflicts[tabId] = WorkspaceScratchConflict(
              localContent: content,
              hostDocument: latest,
            );
          }
        }
      } catch (_) {}
      rethrow;
    } finally {
      if (_pendingWrites[tabId] == pending) _pendingWrites.remove(tabId);
    }
  }

  Stream<WorkspaceScratchDocument?> watch(String tabId) {
    final shared = _shared;
    if (shared == null || !_sharedTabs.contains(tabId)) {
      return const Stream<WorkspaceScratchDocument?>.empty();
    }
    return shared.watchWorkspaceScratch(workspaceId: workspaceId, tabId: tabId);
  }

  WorkspaceScratchDocument? confirmedDocument(String tabId) =>
      _confirmed[tabId];

  WorkspaceScratchConflict? conflictFor(String tabId) => _conflicts[tabId];

  bool isConfirmedLocalWrite(WorkspaceScratchDocument document) {
    if (document.workspaceId != workspaceId ||
        !_sharedTabs.contains(document.tabId)) {
      return false;
    }
    final lastWritten = _lastWritten[document.tabId];
    if (lastWritten != null && _sameDocument(lastWritten, document)) {
      return true;
    }
    final pending = _pendingWrites[document.tabId];
    return pending != null &&
        pending.expectedRevision + 1 == document.revision &&
        pending.content == document.content;
  }

  void acceptRemote(WorkspaceScratchDocument document) {
    if (document.workspaceId == workspaceId &&
        _sharedTabs.contains(document.tabId)) {
      _rememberConfirmed(document.tabId, document);
    }
  }

  Future<void> preserveConflict(
    String tabId,
    String localContent,
    WorkspaceScratchDocument hostDocument,
  ) => _retainConflict(tabId, localContent, hostDocument).then((_) {});

  Future<WorkspaceScratchDocument> resolveConflictUseHost(String tabId) async {
    await _waitForWrites(tabId);
    final shared = _shared;
    if (shared == null) throw StateError('Shared scratch is unavailable.');
    final remote = await shared.readWorkspaceScratch(
      workspaceId: workspaceId,
      tabId: tabId,
    );
    if (remote == null) {
      throw StateError('The Host scratch tab no longer exists.');
    }
    await _local.removeLocalCopy(tabId);
    _conflicts.remove(tabId);
    _rememberConfirmed(tabId, remote);
    _sharedTabs.add(tabId);
    return remote;
  }

  Future<WorkspaceScratchDocument> resolveConflictKeepLocal(
    String tabId,
  ) async {
    await _waitForWrites(tabId);
    final shared = _shared;
    final conflict = _conflicts[tabId];
    if (shared == null || conflict == null) {
      throw StateError('Scratch conflict is no longer available.');
    }
    final saved = await shared.compareAndSetWorkspaceScratch(
      workspaceId: workspaceId,
      tabId: tabId,
      expectedRevision: conflict.hostDocument.revision,
      content: conflict.localContent,
    );
    final readback = await shared.readWorkspaceScratch(
      workspaceId: workspaceId,
      tabId: tabId,
    );
    if (readback == null || !_sameDocument(readback, saved)) {
      throw StateError('Host did not confirm the selected scratch version.');
    }
    await _local.removeLocalCopy(tabId);
    _conflicts.remove(tabId);
    _rememberConfirmed(tabId, readback);
    _lastWritten[tabId] = readback;
    _sharedTabs.add(tabId);
    return readback;
  }

  Future<String> _retainConflict(
    String tabId,
    String localContent,
    WorkspaceScratchDocument hostDocument,
  ) async {
    _conflicts[tabId] = WorkspaceScratchConflict(
      localContent: localContent,
      hostDocument: hostDocument,
    );
    _rememberConfirmed(tabId, hostDocument);
    _sharedTabs.add(tabId);
    await _local.write(tabId, localContent);
    return localContent;
  }

  void _rememberConfirmed(String tabId, WorkspaceScratchDocument document) {
    _revisions[tabId] = document.revision;
    _confirmed[tabId] = document;
  }

  Future<void> _waitForWrites(String tabId) async {
    final pending = _writeTails[tabId];
    if (pending == null) return;
    try {
      await pending;
    } catch (_) {}
  }

  bool _sameDocument(
    WorkspaceScratchDocument left,
    WorkspaceScratchDocument right,
  ) =>
      left.workspaceId == right.workspaceId &&
      left.tabId == right.tabId &&
      left.revision == right.revision &&
      left.content == right.content;

  Future<void> delete(String tabId) => _local.delete(tabId);
}
