import 'dart:async';

import 'package:alera/src/features/workbench/application/source_control_watcher.dart';
import 'package:alera/src/features/workbench/application/workspace_source_control_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_submodule_status_provider.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_git_backend.dart';
import 'fake_source_control_watcher.dart';

const _workspacePath = '/tmp/workspace';

GitStatusResult _statusWith(int entryCount) {
  return GitStatusResult(
    entries: <GitChangeEntry>[
      for (var index = 0; index < entryCount; index += 1)
        GitChangeEntry(
          path: 'file_$index.dart',
          area: .unstaged,
          status: .modified,
          added: 1,
          removed: 0,
        ),
    ],
  );
}

Future<(ProviderContainer, WorkspaceSourceControlController)> _boot(
  FakeGitBackend backend,
  FakeSourceControlWatcher watcher,
) async {
  final container = ProviderContainer(
    overrides: [
      gitBackendProvider.overrideWithValue(backend),
      sourceControlWatcherProvider.overrideWithValue(watcher),
    ],
  );
  final provider = workspaceSourceControlControllerProvider(_workspacePath);
  final subscription = container.listen(provider, (_, _) {});
  addTearDown(subscription.close);
  addTearDown(container.dispose);
  await container.read(provider.future);
  // Let the best-effort, unawaited watcher subscription attach.
  await Future.pause(const Duration(milliseconds: 10));
  return (container, container.read(provider.notifier));
}

void main() {
  test(
    'watcher status publishes even when repository and stash reads block',
    () async {
      final backend = _BlockingMetadataGitBackend()
        ..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, controller) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final repoGate = Completer<void>();
      final stashGate = Completer<void>();
      addTearDown(() {
        if (!repoGate.isCompleted) repoGate.complete();
        if (!stashGate.isCompleted) stashGate.complete();
      });
      backend.beforeRepositoryState = (_) => repoGate.future;
      backend.stashGate = stashGate;
      final initial = container.read(provider).requireValue;
      backend.gitStatusResult = _statusWith(2);
      watcher.emitChange();
      await _eventually(
        () => container.read(provider).requireValue.status.entries.length == 2,
      );
      final first = container.read(provider).requireValue;
      expect(first.repositoryState, same(initial.repositoryState));
      expect(first.stashes, same(initial.stashes));
      expect(first.isBusy, isFalse);
      expect(repoGate.isCompleted, isFalse);
      expect(stashGate.isCompleted, isFalse);
      expect(
        backend.calls.where((call) => call.method == 'repositoryState').length,
        2,
      );
      expect(
        backend.calls.where((call) => call.method == 'listStashes').length,
        2,
      );

      // Neither an external edit nor a foreground stage waits behind metadata.
      backend.gitStatusResult = _statusWith(3);
      watcher.emitChange();
      await _eventually(
        () => container.read(provider).requireValue.status.entries.length == 3,
      );
      backend.gitStatusResult = _statusWith(4);
      await controller.stage('file_0.dart').timeout(const Duration(seconds: 3));
      expect(
        container.read(provider).requireValue.status.entries,
        hasLength(4),
      );
      expect(
        backend.calls.where((call) => call.method == 'repositoryState').length,
        2,
      );
      expect(
        backend.calls.where((call) => call.method == 'listStashes').length,
        2,
      );

      backend.gitRepositoryStateResult = const GitRepositoryState(
        branch: 'new-branch',
      );
      backend.gitStashEntries = const [
        GitStashEntry(
          index: 0,
          reference: 'stash@{0}',
          message: 'new',
          oid: 'new-oid',
        ),
      ];
      // The old stash read captures its old data before blocking. Its
      // completion must not erase the later stage or publish stale metadata.
      repoGate.complete();
      stashGate.complete();
      await _eventually(
        () =>
            container.read(provider).requireValue.repositoryState.branch ==
            'new-branch',
      );
      final finalState = container.read(provider).requireValue;
      expect(finalState.status.entries, hasLength(4));
      expect(finalState.stashes.single.oid, 'new-oid');
      expect(
        backend.calls.where((call) => call.method == 'repositoryState').length,
        3,
      );
      expect(
        backend.calls.where((call) => call.method == 'listStashes').length,
        3,
      );
    },
  );

  test(
    'continuous watcher notifications cannot starve the status scan',
    () async {
      final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, _) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      backend.gitStatusResult = _statusWith(5);
      final storm = Timer.periodic(const Duration(milliseconds: 30), (_) {
        watcher.emitChange();
      });
      try {
        await _eventually(
          () =>
              container.read(provider).requireValue.status.entries.length == 5,
        );
        expect(storm.isActive, isTrue);
      } finally {
        storm.cancel();
      }
    },
  );

  test(
    'watch notifications during initial load queue a fresh status read',
    () async {
      final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      final gate = Completer<void>();
      backend.beforeRepositoryState = (_) => gate.future;
      final container = ProviderContainer(
        overrides: [
          gitBackendProvider.overrideWithValue(backend),
          sourceControlWatcherProvider.overrideWithValue(watcher),
        ],
      );
      addTearDown(() async {
        if (!gate.isCompleted) gate.complete();
        container.dispose();
        await watcher.dispose();
      });
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      container.listen(provider, (_, _) {});
      final initial = container.read(provider.future);
      await _eventually(() => watcher.startCount == 1);
      await Future.pause(const Duration(milliseconds: 20));
      backend.gitStatusResult = _statusWith(3);
      watcher.emitChange();
      await Future.pause(const Duration(milliseconds: 300));
      expect(backend.calls.where((call) => call.method == 'status').length, 1);
      gate.complete();
      expect((await initial).status.entries, hasLength(1));
      await _eventually(
        () => container.read(provider).requireValue.status.entries.length == 3,
      );
      expect(backend.calls.where((call) => call.method == 'status').length, 2);
    },
  );

  test(
    'unchanged watcher summary publishes revision with reused payloads',
    () async {
      final backend = FakeGitBackend()..gitStatusResult = _statusWith(4);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, _) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final before = container.read(provider).requireValue;
      final updated = Completer<WorkspaceSourceControlState>();
      final subscription = container.listen(provider, (_, next) {
        final data = next.asData?.value;
        if (data != null &&
            data.revision > before.revision &&
            !updated.isCompleted) {
          updated.complete(data);
        }
      });
      addTearDown(subscription.close);
      // A new, value-equal result should reuse the previous projections but
      // still invalidate commit history even when counts/messages did not move.
      backend.gitStatusResult = _statusWith(4);
      watcher.emitChange();
      final after = await updated.future.timeout(const Duration(seconds: 5));
      expect(after.revision, before.revision + 1);
      expect(identical(after.status, before.status), isTrue);
      expect(identical(after.repositoryState, before.repositoryState), isTrue);
      expect(identical(after.stashes, before.stashes), isTrue);
    },
  );

  test(
    'stage publishes status before repository metadata refresh completes',
    () async {
      final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, controller) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final repositoryGate = Completer<void>();
      final stashCallsBefore = backend.calls
          .where((call) => call.method == 'listStashes')
          .length;

      backend.beforeRepositoryState = (_) => repositoryGate.future;
      backend.gitStatusResult = GitStatusResult(
        entries: const <GitChangeEntry>[
          GitChangeEntry(
            path: 'file_0.dart',
            area: .staged,
            status: .modified,
            added: 1,
            removed: 0,
          ),
        ],
      );

      await controller.stage('file_0.dart');

      final afterStage = container.read(provider).requireValue;
      expect(afterStage.isBusy, isFalse);
      expect(afterStage.status.entries.single.area, GitChangeArea.staged);
      expect(
        backend.calls.where((call) => call.method == 'listStashes').length,
        stashCallsBefore,
      );
      expect(
        backend.calls.where((call) => call.method == 'repositoryState').length,
        greaterThanOrEqualTo(2),
      );

      repositoryGate.complete();
      await Future.pause(const Duration(milliseconds: 10));
    },
  );

  test(
    'manual refresh requested during an action is queued, not discarded',
    () async {
      final backend = _BlockingFetchGitBackend()
        ..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, controller) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final action = controller.fetch();
      await Future.pause(const Duration(milliseconds: 20));
      expect(container.read(provider).requireValue.isBusy, isTrue);

      final first = controller.refresh();
      final second = controller.refresh();
      expect(identical(first, second), isTrue);
      backend.gitStatusResult = _statusWith(4);
      backend.gate.complete();
      await action;
      await Future.wait([first, second]);
      expect(
        container.read(provider).requireValue.status.entries,
        hasLength(4),
      );
      expect(container.read(provider).requireValue.isBusy, isFalse);
      expect(
        backend.calls.where((call) => call.method == 'status').length,
        greaterThanOrEqualTo(3),
      );
    },
  );

  test(
    'manual refresh publishes file changes before slow repository metadata',
    () async {
      final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, controller) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final gate = Completer<void>();
      backend.beforeRepositoryState = (_) => gate.future;
      backend.gitStatusResult = _statusWith(3);
      await controller.refresh();
      expect(
        container.read(provider).requireValue.status.entries,
        hasLength(3),
      );
      expect(container.read(provider).requireValue.isBusy, isFalse);
      gate.complete();
      await Future.pause(const Duration(milliseconds: 40));
    },
  );
  test(
    'rapid fast actions coalesce metadata reads and keep pending stash refresh',
    () async {
      final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, controller) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final firstGate = Completer<void>();
      final trailingGate = Completer<void>();
      final trailingStarted = Completer<void>();
      var metadataCalls = 0;
      var active = 0;
      var peak = 0;
      final stashCallsBefore = backend.calls
          .where((call) => call.method == 'listStashes')
          .length;
      backend.beforeRepositoryState = (_) async {
        metadataCalls += 1;
        active += 1;
        if (active > peak) peak = active;
        try {
          if (metadataCalls == 1) {
            await firstGate.future;
          } else {
            if (!trailingStarted.isCompleted) trailingStarted.complete();
            await trailingGate.future;
          }
        } finally {
          active -= 1;
        }
      };
      addTearDown(() {
        if (!firstGate.isCompleted) firstGate.complete();
        if (!trailingGate.isCompleted) trailingGate.complete();
      });

      // Manual refresh starts a repository/stash read. While it is blocked,
      // all twenty local actions must still publish their own file status.
      await controller.refresh();
      for (var i = 1; i <= 20; i += 1) {
        backend.gitStatusResult = _statusWith(i + 1);
        await controller.stage('file_0.dart');
        expect(
          container.read(provider).requireValue.status.entries,
          hasLength(i + 1),
        );
        expect(container.read(provider).requireValue.isBusy, isFalse);
      }
      expect(metadataCalls, 1);
      expect(peak, 1);
      expect(
        backend.calls.where((call) => call.method == 'listStashes').length,
        stashCallsBefore + 1,
      );
      backend.gitRepositoryStateResult = const GitRepositoryState(
        branch: 'updated',
        ahead: 2,
      );
      backend.gitStashEntries = const [
        GitStashEntry(
          index: 0,
          reference: 'stash@{0}',
          message: 'new',
          oid: 'abc',
        ),
      ];
      firstGate.complete();
      await trailingStarted.future.timeout(const Duration(seconds: 2));
      // The old generation must not publish even if its read completes.
      expect(
        container.read(provider).requireValue.repositoryState.branch,
        'main',
      );
      expect(container.read(provider).requireValue.stashes, isEmpty);
      expect(metadataCalls, 2);
      expect(peak, 1);
      trailingGate.complete();
      await Future.pause(const Duration(milliseconds: 40));

      final next = container.read(provider).requireValue;
      expect(next.status.entries, hasLength(21));
      expect(next.repositoryState.branch, 'updated');
      expect(next.repositoryState.ahead, 2);
      expect(next.stashes.single.message, 'new');
      expect(metadataCalls, 2);
      expect(
        backend.calls.where((call) => call.method == 'listStashes').length,
        stashCallsBefore + 2,
      );
    },
  );

  test('a failed metadata read releases the latest queued request', () async {
    final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (container, controller) = await _boot(backend, watcher);
    final provider = workspaceSourceControlControllerProvider(_workspacePath);
    final firstGate = Completer<void>();
    var calls = 0;
    backend.beforeRepositoryState = (_) async {
      calls += 1;
      if (calls == 1) {
        await firstGate.future;
        throw StateError('simulated metadata failure');
      }
    };
    addTearDown(() {
      if (!firstGate.isCompleted) firstGate.complete();
    });
    await controller.stage('file_0.dart');
    await controller.stage('file_0.dart');
    expect(calls, 1);
    backend.gitRepositoryStateResult = const GitRepositoryState(
      branch: 'fresh',
    );
    firstGate.complete();
    await Future.pause(const Duration(milliseconds: 40));
    expect(calls, 2);
    expect(
      container.read(provider).requireValue.repositoryState.branch,
      'fresh',
    );
  });

  test(
    'disposing cancels queued fast metadata without starting a new read',
    () async {
      final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final container = ProviderContainer(
        overrides: [
          gitBackendProvider.overrideWithValue(backend),
          sourceControlWatcherProvider.overrideWithValue(watcher),
        ],
      );
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final subscription = container.listen(provider, (_, _) {});
      await container.read(provider.future);
      final controller = container.read(provider.notifier);
      final gate = Completer<void>();
      var calls = 0;
      backend.beforeRepositoryState = (_) async {
        calls += 1;
        await gate.future;
      };
      try {
        await controller.stage('file_0.dart');
        await controller.stage('file_0.dart');
        expect(calls, 1);
      } finally {
        subscription.close();
        container.dispose();
        gate.complete();
      }
      await Future.pause(const Duration(milliseconds: 40));
      expect(calls, 1);
    },
  );
  test('a watch signal reloads source control state', () async {
    final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (container, _) = await _boot(backend, watcher);
    final provider = workspaceSourceControlControllerProvider(_workspacePath);

    expect(container.read(provider).requireValue.status.entries, hasLength(1));
    expect(watcher.startCount, 1);

    // Simulate an external change picked up by the native watcher.
    backend.gitStatusResult = _statusWith(3);
    watcher.emitChange();
    await Future.pause(const Duration(milliseconds: 350));

    expect(container.read(provider).requireValue.status.entries, hasLength(3));
  });

  test('watch signals are deferred while an action is in flight', () async {
    final backend = _BlockingFetchGitBackend()
      ..gitStatusResult = _statusWith(1);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (container, controller) = await _boot(backend, watcher);
    final provider = workspaceSourceControlControllerProvider(_workspacePath);

    final fetchFuture = controller.fetch();
    await Future.pause(const Duration(milliseconds: 10));
    expect(container.read(provider).requireValue.isBusy, isTrue);

    // External change arrives mid-action: it must not reload yet.
    backend.gitStatusResult = _statusWith(5);
    watcher.emitChange();
    await Future.pause(const Duration(milliseconds: 350));
    expect(container.read(provider).requireValue.status.entries, hasLength(1));
    expect(container.read(provider).requireValue.isBusy, isTrue);

    // Action completes and reloads, surfacing the latest status.
    backend.gate.complete();
    await fetchFuture;
    expect(container.read(provider).requireValue.isBusy, isFalse);
    expect(container.read(provider).requireValue.status.entries, hasLength(5));
  });

  test(
    'watch signals queue a trailing reload while one is in flight',
    () async {
      final backend = _BlockingStatusGitBackend()
        ..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, _) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      final gate = Completer<void>();

      backend.statusGates.add(gate);
      backend.gitStatusResult = _statusWith(2);
      watcher.emitChange();
      await Future.pause(const Duration(milliseconds: 350));

      backend.gitStatusResult = _statusWith(3);
      watcher.emitChange();
      await Future.pause(const Duration(milliseconds: 10));
      gate.complete();
      await Future.pause(const Duration(milliseconds: 450));

      expect(
        container.read(provider).requireValue.status.entries,
        hasLength(3),
      );
      expect(
        backend.calls.where((call) => call.method == 'status').length,
        greaterThanOrEqualTo(3),
      );
    },
  );

  test('a stale watcher reload cannot overwrite a newer refresh', () async {
    final backend = _BlockingStatusGitBackend()
      ..gitStatusResult = _statusWith(1);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (container, controller) = await _boot(backend, watcher);
    final provider = workspaceSourceControlControllerProvider(_workspacePath);
    final staleGate = Completer<void>();
    backend.statusGates.add(staleGate);

    watcher.emitChange();
    for (
      var attempt = 0;
      attempt < 80 &&
          backend.calls.where((call) => call.method == 'status').length < 2;
      attempt += 1
    ) {
      await Future.pause(const Duration(milliseconds: 10));
    }
    expect(
      backend.calls.where((call) => call.method == 'status').length,
      greaterThanOrEqualTo(2),
    );

    backend.gitStatusResult = _statusWith(2);
    await controller.refresh();
    expect(container.read(provider).requireValue.status.entries, hasLength(2));

    staleGate.complete();
    await Future.pause(const Duration(milliseconds: 20));
    expect(container.read(provider).requireValue.status.entries, hasLength(2));
    expect(controller.staleCompletionCount, 1);
  });

  test(
    'sustained watch churn backs off instead of scanning every few hundred ms',
    () async {
      final backend = _BlockingStatusGitBackend()
        ..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      await _boot(backend, watcher);

      int statusCalls() =>
          backend.calls.where((call) => call.method == 'status').length;

      // One churn cycle: a signal triggers a reload that blocks on a gate,
      // then a second signal lands while the scan is genuinely in flight so
      // it is queued rather than replacing the pending trigger, then the
      // gate releases. Cycles run back-to-back so each scheduled replay is
      // caught by the next cycle's gate, keeping the backlog non-empty like
      // a real file storm.
      Future<void> churnCycle() async {
        final gate = Completer<void>();
        backend.statusGates.add(gate);
        final before = statusCalls();
        watcher.emitChange();
        while (statusCalls() == before) {
          await Future.pause(const Duration(milliseconds: 25));
        }
        watcher.emitChange();
        await Future.pause(const Duration(milliseconds: 350));
        gate.complete();
        await Future.pause(const Duration(milliseconds: 50));
      }

      await churnCycle();
      await churnCycle();
      await churnCycle();
      final callsAfterCycles = statusCalls();

      // The third consecutive queued replay waits out the longest cooldown; a
      // fixed 250ms debounce would already have fired by now.
      await Future.pause(const Duration(milliseconds: 600));
      expect(statusCalls(), callsAfterCycles);

      await Future.pause(const Duration(milliseconds: 600));
      expect(statusCalls(), callsAfterCycles + 1);
    },
  );

  test('watch reload cadence recovers once the burst ends', () async {
    final backend = _BlockingStatusGitBackend()
      ..gitStatusResult = _statusWith(1);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    await _boot(backend, watcher);

    int statusCalls() =>
        backend.calls.where((call) => call.method == 'status').length;

    final gate = Completer<void>();
    backend.statusGates.add(gate);
    watcher.emitChange();
    await Future.pause(const Duration(milliseconds: 350));
    watcher.emitChange();
    await Future.pause(const Duration(milliseconds: 350));
    gate.complete();
    await Future.pause(const Duration(milliseconds: 400));
    final callsAfterBurst = statusCalls();

    // The burst has ended: a later single signal must reload promptly again.
    watcher.emitChange();
    await Future.pause(const Duration(milliseconds: 350));
    expect(statusCalls(), callsAfterBurst + 1);
  });

  test(
    'reconnects after watcher stream closes and reconciles missed changes',
    () async {
      final backend = FakeGitBackend()..gitStatusResult = _statusWith(1);
      final watcher = FakeSourceControlWatcher();
      addTearDown(watcher.dispose);
      final (container, _) = await _boot(backend, watcher);
      final provider = workspaceSourceControlControllerProvider(_workspacePath);
      expect(watcher.startCount, 1);

      backend.gitStatusResult = _statusWith(2);
      await watcher.closeStream();
      // The lost-stream reconciliation runs before the delayed reconnect.
      await Future.pause(const Duration(milliseconds: 450));
      expect(watcher.startCount, 2);
      expect(watcher.stopCount, greaterThanOrEqualTo(1));
      expect(
        container.read(provider).requireValue.status.entries,
        hasLength(2),
      );

      backend.gitStatusResult = _statusWith(3);
      watcher.emitChange();
      await Future.pause(const Duration(milliseconds: 300));
      expect(
        container.read(provider).requireValue.status.entries,
        hasLength(3),
      );
    },
  );
  test('disposing the controller stops the watcher', () async {
    final backend = FakeGitBackend()..gitStatusResult = _statusWith(0);
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final container = ProviderContainer(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        sourceControlWatcherProvider.overrideWithValue(watcher),
      ],
    );
    final provider = workspaceSourceControlControllerProvider(_workspacePath);
    final subscription = container.listen(provider, (_, _) {});
    await container.read(provider.future);
    await Future.pause(const Duration(milliseconds: 10));
    expect(watcher.startCount, 1);

    subscription.close();
    container.dispose();
    await Future.pause(const Duration(milliseconds: 10));

    expect(watcher.stopCount, 1);
  });

  test('parent actions ignore submodule worktree-only entries', () async {
    final backend = FakeGitBackend();
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (_, controller) = await _boot(backend, watcher);
    const entry = GitChangeEntry(
      path: 'modules/sample',
      area: .unstaged,
      status: .modified,
      submodule: GitSubmoduleStatus(
        commitChanged: false,
        trackedChanges: true,
        untrackedChanges: false,
        inspectable: true,
      ),
    );

    await controller.stageEntry(entry);
    await controller.discardEntry(entry);

    expect(backend.calls.where((call) => call.method == 'stage'), isEmpty);
    expect(backend.calls.where((call) => call.method == 'discard'), isEmpty);
  });

  test('one-sided submodule ranges are not expandable', () {
    const entry = GitChangeEntry(
      path: 'modules/sample',
      area: .staged,
      status: .deleted,
      submodule: GitSubmoduleStatus(
        commitChanged: true,
        trackedChanges: false,
        untrackedChanges: false,
        inspectable: false,
      ),
    );

    expect(entry.isExpandableSubmodule, isFalse);
    expect(entry.canDiscardFromParent, isFalse);
  });

  test('submodule provider loads lazily and prefixes child paths', () async {
    final backend = FakeGitBackend()
      ..gitSubmoduleStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/child.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );
    final watcher = FakeSourceControlWatcher();
    addTearDown(watcher.dispose);
    final (container, _) = await _boot(backend, watcher);
    final provider = workspaceSubmoduleStatusProvider(
      workspacePath: _workspacePath,
      submodulePath: 'modules/sample',
      area: .staged,
    );

    expect(
      backend.calls.where((call) => call.method == 'submoduleStatus'),
      isEmpty,
    );
    final result = await container.read(provider.future);

    expect(result.entries.single.path, 'modules/sample/lib/child.dart');
    expect(result.entries.single.area, GitChangeArea.staged);
    expect(result.entries.single.submoduleRoot, 'modules/sample');
    expect(
      backend.calls
          .where((call) => call.method == 'submoduleStatus')
          .single
          .args,
      <String, Object?>{
        'path': _workspacePath,
        'submodulePath': 'modules/sample',
        'area': GitChangeArea.staged,
      },
    );
  });
}

Future<void> _eventually(bool Function() predicate) async {
  final clock = Stopwatch()..start();
  while (!predicate()) {
    if (clock.elapsed > const Duration(seconds: 4)) {
      fail('Timed out awaiting current source control state');
    }
    await Future.pause(const Duration(milliseconds: 10));
  }
}

class _BlockingMetadataGitBackend extends FakeGitBackend {
  Completer<void>? stashGate;

  @override
  Future<List<GitStashEntry>> listStashes(String path) async {
    final result = await super.listStashes(path);
    await stashGate?.future;
    return result;
  }
}

class _BlockingFetchGitBackend extends FakeGitBackend {
  final Completer<void> gate = Completer<void>();

  @override
  Future<void> fetch(String path) async {
    await gate.future;
  }
}

class _BlockingStatusGitBackend extends FakeGitBackend {
  final List<Completer<void>> statusGates = <Completer<void>>[];

  @override
  Future<GitStatusResult> status(String path) async {
    calls.add(GitBackendCall('status', <String, Object?>{'path': path}));
    final result = gitStatusResult;
    if (statusGates.isNotEmpty) {
      await statusGates.removeAt(0).future;
    }
    return result;
  }
}
