import 'dart:io';

import 'package:alera/src/features/workbench/application/untitled_draft_store.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/application/workbench_repository.dart';
import 'package:alera/src/features/workbench/application/workspace_scratch_drafts.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late Directory support;
  late UntitledDraftStore local;

  setUp(() async {
    support = await Directory.systemTemp.createTemp('shared-scratch-');
    local = UntitledDraftStore(supportDirectory: () async => support);
  });

  tearDown(() async {
    if (await support.exists()) await support.delete(recursive: true);
  });

  test(
    'a nonempty classic scratch compares clean against its Host baseline',
    () {
      final document = EditorDocumentSession();
      document.acceptUntitled('existing Host text');
      document.setSharedScratchSyncedContent('existing Host text');

      expect(document.isDirty, isTrue);
      expect(
        document.matchesSharedScratchSyncedContent('existing Host text'),
        isTrue,
      );
      document.acceptUntitled('new Host text');
      document.setSharedScratchSyncedContent('new Host text');
      expect(document.currentText, 'new Host text');
    },
  );

  test('migrates a local draft only after Host readback confirms it', () async {
    await local.write('tab-1', 'classic draft');
    final host = _ScratchRepository();
    host.seed('workspace-1', 'tab-1', '', revision: 0);
    final drafts = WorkspaceScratchDrafts(
      workspaceId: 'workspace-1',
      local: local,
      shared: host,
    );

    expect(await drafts.read('tab-1'), 'classic draft');
    expect(host.document('workspace-1', 'tab-1')?.content, 'classic draft');
    expect(await local.read('tab-1'), isNull);
  });

  test(
    'recognizes its own Host write without replacing newer editor text',
    () async {
      final host = _ScratchRepository();
      host.seed('workspace-1', 'tab-1', '', revision: 0);
      final drafts = WorkspaceScratchDrafts(
        workspaceId: 'workspace-1',
        local: local,
        shared: host,
      );
      expect(await drafts.read('tab-1'), isNull);

      await drafts.write('tab-1', 'sent snapshot');
      final remote = host.document('workspace-1', 'tab-1')!;

      expect(drafts.isConfirmedLocalWrite(remote), isTrue);
      drafts.acceptRemote(remote);
      expect(host.document('workspace-1', 'tab-1')?.content, 'sent snapshot');
    },
  );

  test(
    'a stale writer keeps a local recovery copy instead of overwriting Host',
    () async {
      final host = _ScratchRepository();
      final first = WorkspaceScratchDrafts(
        workspaceId: 'workspace-1',
        local: local,
        shared: host,
      );
      final second = WorkspaceScratchDrafts(
        workspaceId: 'workspace-1',
        local: UntitledDraftStore(supportDirectory: () async => support),
        shared: host,
      );
      host.seed('workspace-1', 'tab-1', 'newer Host text', revision: 4);
      expect(await first.read('tab-1'), 'newer Host text');
      expect(await second.read('tab-1'), 'newer Host text');
      await first.write('tab-1', 'first update');

      await expectLater(
        second.write('tab-1', 'stale update'),
        throwsA(anything),
      );
      expect(host.document('workspace-1', 'tab-1')?.content, 'first update');
      expect(second.conflictFor('tab-1')?.hostDocument.content, 'first update');
      expect(
        await UntitledDraftStore(supportDirectory: () async => support)
            .read('tab-1'),
        'stale update',
      );
    },
  );

  test(
    'opens a local draft and preserves both copies on migration conflict',
    () async {
      await local.write('tab-1', 'classic draft');
      final host = _ScratchRepository(corruptReadback: true);
      host.seed('workspace-1', 'tab-1', '', revision: 0);
      final drafts = WorkspaceScratchDrafts(
        workspaceId: 'workspace-1',
        local: local,
        shared: host,
      );

      expect(await drafts.read('tab-1'), 'classic draft');
      expect(drafts.conflictFor('tab-1')?.localContent, 'classic draft');
      expect(await local.read('tab-1'), 'classic draft');
    },
  );

  test(
    'opens a true conflict with both local and Host versions preserved',
    () async {
      await local.write('tab-1', 'local recovery version');
      final host = _ScratchRepository();
      host.seed('workspace-1', 'tab-1', 'Host version', revision: 2);
      final drafts = WorkspaceScratchDrafts(
        workspaceId: 'workspace-1',
        local: local,
        shared: host,
      );

      expect(await drafts.read('tab-1'), 'local recovery version');
      expect(drafts.conflictFor('tab-1')?.hostDocument.content, 'Host version');
      expect(await local.read('tab-1'), 'local recovery version');
      expect(host.document('workspace-1', 'tab-1')?.content, 'Host version');
    },
  );

  test(
    'a failed write is removed after recovery and the tab reopens',
    () async {
      final host = _ScratchRepository();
      host.seed('workspace-1', 'tab-1', 'base', revision: 1);
      final drafts = WorkspaceScratchDrafts(
        workspaceId: 'workspace-1',
        local: local,
        shared: host,
      );
      expect(await drafts.read('tab-1'), 'base');

      host.online = false;
      await expectLater(
        drafts.write('tab-1', 'offline edit'),
        throwsStateError,
      );
      expect(await local.read('tab-1'), 'offline edit');

      host.online = true;
      await drafts.write('tab-1', 'offline edit');
      expect(await local.read('tab-1'), isNull);
      final reopened = WorkspaceScratchDrafts(
        workspaceId: 'workspace-1',
        local: local,
        shared: host,
      );
      expect(await reopened.read('tab-1'), 'offline edit');
    },
  );

  test(
    'consecutive writes use the revision from the preceding write',
    () async {
      final host = _ScratchRepository(
        writeDelay: const Duration(milliseconds: 10),
      );
      host.seed('workspace-1', 'tab-1', '', revision: 0);
      final drafts = WorkspaceScratchDrafts(
        workspaceId: 'workspace-1',
        local: local,
        shared: host,
      );
      await drafts.read('tab-1');

      await Future.wait(<Future<void>>[
        drafts.write('tab-1', 'first snapshot'),
        drafts.write('tab-1', 'second snapshot'),
      ]);

      expect(host.expectedRevisions, <int>[0, 1]);
      expect(host.document('workspace-1', 'tab-1')?.content, 'second snapshot');
    },
  );

  test(
    'same text at a newer Host revision is not treated as its own write',
    () async {
      final host = _ScratchRepository();
      host.seed('workspace-1', 'tab-1', '', revision: 0);
      final drafts = WorkspaceScratchDrafts(
        workspaceId: 'workspace-1',
        local: local,
        shared: host,
      );
      await drafts.read('tab-1');
      await drafts.write('tab-1', 'a');
      final ownWrite = host.document('workspace-1', 'tab-1')!;
      expect(drafts.isConfirmedLocalWrite(ownWrite), isTrue);

      host.seed('workspace-1', 'tab-1', 'ab', revision: 2);
      host.seed('workspace-1', 'tab-1', 'a', revision: 3);
      expect(
        drafts.isConfirmedLocalWrite(host.document('workspace-1', 'tab-1')!),
        isFalse,
      );
    },
  );

  test('an older Host leaves the original local draft flow active', () async {
    await local.write('tab-1', 'local only');
    final drafts = WorkspaceScratchDrafts(
      workspaceId: 'workspace-1',
      local: local,
      shared: _ScratchRepository(supported: false),
    );

    expect(await drafts.read('tab-1'), 'local only');
    await drafts.write('tab-1', 'local update');
    expect(await local.read('tab-1'), 'local update');
  });
}

final class _ScratchRepository implements WorkbenchSharedScratchRepository {
  _ScratchRepository({
    this.supported = true,
    this.corruptReadback = false,
    this.writeDelay = Duration.zero,
  });

  final bool supported;
  final bool corruptReadback;
  final Duration writeDelay;
  bool online = true;
  final List<int> expectedRevisions = <int>[];
  bool _nextReadbackIsCorrupt = false;
  final Map<String, WorkspaceScratchDocument> documents = {};

  String _key(String workspaceId, String tabId) => '$workspaceId:$tabId';

  WorkspaceScratchDocument? document(String workspaceId, String tabId) =>
      documents[_key(workspaceId, tabId)];

  void seed(
    String workspaceId,
    String tabId,
    String content, {
    required int revision,
  }) {
    documents[_key(workspaceId, tabId)] = WorkspaceScratchDocument(
      workspaceId: workspaceId,
      tabId: tabId,
      content: content,
      revision: revision,
    );
  }

  @override
  Future<bool> supportsSharedScratch() async => supported;

  @override
  Future<WorkspaceScratchDocument?> readWorkspaceScratch({
    required String workspaceId,
    required String tabId,
  }) async {
    if (!online) throw StateError('offline');
    final current = document(workspaceId, tabId);
    if (_nextReadbackIsCorrupt && current != null) {
      _nextReadbackIsCorrupt = false;
      return WorkspaceScratchDocument(
        workspaceId: current.workspaceId,
        tabId: current.tabId,
        content: '${current.content} mismatch',
        revision: current.revision,
      );
    }
    return current;
  }

  @override
  Future<WorkspaceScratchDocument> compareAndSetWorkspaceScratch({
    required String workspaceId,
    required String tabId,
    required int expectedRevision,
    required String content,
  }) async {
    expectedRevisions.add(expectedRevision);
    if (!online) throw StateError('offline');
    if (writeDelay > Duration.zero) await Future<void>.delayed(writeDelay);
    final key = _key(workspaceId, tabId);
    final current = documents[key];
    final revision = current?.revision ?? 0;
    if (revision != expectedRevision) {
      throw StateError('workspace_scratch_revision_conflict');
    }
    final saved = WorkspaceScratchDocument(
      workspaceId: workspaceId,
      tabId: tabId,
      content: content,
      revision: revision + 1,
    );
    documents[key] = saved;
    _nextReadbackIsCorrupt = corruptReadback;
    return saved;
  }

  @override
  Stream<WorkspaceScratchDocument?> watchWorkspaceScratch({
    required String workspaceId,
    required String tabId,
  }) => Stream<WorkspaceScratchDocument?>.empty();
}
