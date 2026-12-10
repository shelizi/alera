import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_rows.dart';
import 'package:flutter_test/flutter_test.dart';

MobileGitReadKey key(
  String view, {
  String host = 'host',
  String workspace = 'ws',
  Object? perspective,
}) => (host: host, workspace: workspace, view: view, perspective: perspective);

MobileWorkspaceGitStatus status(String path) => MobileWorkspaceGitStatus(
  items: [
    MobileWorkspaceGitStatusEntry(relativePath: path, status: 'modified'),
  ],
  truncated: false,
);

MobileWorkspaceGitHistory history(String message, {bool checkout = false}) =>
    MobileWorkspaceGitHistory(
      branch: 'main',
      commits: [
        MobileWorkspaceGitCommit(
          id: 'a' * 40,
          summary: 'commit',
          message: message,
          author: 'Test',
          timestamp: 1,
          parents: const [],
        ),
      ],
      checkoutSupported: checkout,
    );

void main() {
  test(
    'identical history viewport notifications retain TTL, recency and scope',
    () {
      var now = DateTime(2026, 12, 10);
      final cache = MobileGitReadCache(now: () => now);
      final source = Object();
      final view = key('historyViewport', perspective: 'tab-1');
      const MobileGitHistoryViewport viewport = (
        query: 'graph',
        showGraph: true,
        fitGraph: false,
        firstLane: 12,
        laneSpacing: 8.0,
        anchor: (commitId: 'commit-600', fraction: .25, headerOffset: 0.0),
      );
      cache.remember(view, source, viewport);
      for (var i = 0; i < MobileGitReadCache.maxEntries - 1; i++) {
        cache.remember(key('status', perspective: i), source, status('file$i'));
      }
      now = now.add(const Duration(minutes: 4));
      for (var i = 0; i < 100; i++) {
        cache.remember(view, source, viewport);
      }
      expect(cache.length, MobileGitReadCache.maxEntries);
      cache.remember(key('status', perspective: 'new'), source, status('new'));
      now = now.add(const Duration(minutes: 2));
      expect(cache.peek<MobileGitHistoryViewport>(view, source), viewport);
      expect(
        cache.peek<MobileWorkspaceGitStatus>(
          key('status', perspective: 0),
          source,
        ),
        isNull,
      );
      final replacement = Object();
      cache.remember(view, replacement, viewport);
      expect(cache.peek<MobileGitHistoryViewport>(view, replacement), viewport);
      cache.clear();
      cache.remember(view, replacement, viewport);
      expect(cache.length, 1);
      now = now.add(const Duration(minutes: 6));
      expect(cache.peek<MobileGitHistoryViewport>(view, replacement), isNull);
    },
  );

  test(
    'unchanged status rows are reused but stage flags and metadata are fresh',
    () {
      final old = MobileWorkspaceGitStatus(
        items: [
          MobileWorkspaceGitStatusEntry(
            relativePath: 'a',
            status: 'modified',
            unstaged: true,
          ),
          MobileWorkspaceGitStatusEntry(
            relativePath: 'b',
            status: 'modified',
            unstaged: true,
          ),
          MobileWorkspaceGitStatusEntry(
            relativePath: 'removed',
            status: 'added',
            untracked: true,
          ),
        ],
        truncated: false,
        checkoutSupported: true,
      );
      final fresh = MobileWorkspaceGitStatus(
        items: [
          MobileWorkspaceGitStatusEntry(
            relativePath: 'b',
            status: 'modified',
            unstaged: true,
          ),
          MobileWorkspaceGitStatusEntry(
            relativePath: 'a',
            status: 'modified',
            staged: true,
          ),
          MobileWorkspaceGitStatusEntry(
            relativePath: 'new',
            status: 'added',
            untracked: true,
          ),
        ],
        truncated: true,
        detachedHead: true,
      );
      final result = reuseMobileGitStatusRows(old, fresh);
      expect(result.items.map((e) => e.relativePath), ['b', 'a', 'new']);
      expect(result.items.first, same(old.items[1]));
      expect(result.items[1], same(fresh.items[1]));
      expect(result.truncated, isTrue);
      expect(result.detachedHead, isTrue);
      expect(result.checkoutSupported, isFalse);
    },
  );

  test(
    'branch row reuse never retains old protection or workspace identity',
    () {
      MobileLocalBranchCatalog catalog(
        String instance, {
        bool protected = false,
        bool busy = false,
      }) => MobileLocalBranchCatalog(
        workspaceId: 'ws',
        projectId: 'p',
        instanceId: instance,
        branch: 'main',
        headOid: 'a' * 40,
        operationInProgress: busy,
        truncated: false,
        remoteActions: !busy,
        items: [
          MobileLocalBranch(
            name: 'main',
            oid: 'a' * 40,
            protected: true,
            merged: true,
          ),
          MobileLocalBranch(
            name: 'topic',
            oid: 'b' * 40,
            protected: protected,
            merged: false,
          ),
        ],
        remoteItems: [
          MobileLocalBranch(
            name: 'origin/main',
            oid: 'a' * 40,
            protected: true,
            merged: true,
            remote: true,
          ),
        ],
      );
      final old = catalog('instance');
      final fresh = catalog('instance', protected: true, busy: true);
      final result = reuseMobileGitBranchRows(old, fresh);
      expect(result.items.first, same(old.items.first));
      expect(result.items.last, same(fresh.items.last));
      expect(result.items.last.protected, isTrue);
      expect(result.remoteItems!.single, same(old.remoteItems!.single));
      expect(result.operationInProgress, isTrue);
      expect(result.remoteActions, isFalse);
      final replaced = catalog('different');
      expect(reuseMobileGitBranchRows(old, replaced), same(replaced));
    },
  );

  test('identical initial reads coalesce; explicit refresh supersedes without stale publication', () async {
    final cache = MobileGitReadCache();
    final source = Object();
    final initial = Completer<MobileWorkspaceGitStatus>();
    final refresh = Completer<MobileWorkspaceGitStatus>();
    var requests = 0;
    Future<MobileWorkspaceGitStatus> read() {
      requests++;
      return initial.future;
    }

    final k = key('status');
    final a = cache.load(k, source, read, joinInitial: true);
    final b = cache.load(k, source, read, joinInitial: true);
    expect(a, same(b));
    expect(requests, 1);
    final fresh = cache.load(k, source, () {
      requests++;
      return refresh.future;
    });
    expect(requests, 2);
    refresh.complete(status('fresh'));
    await fresh;
    initial.complete(status('old'));
    await a;
    expect(
      cache
          .peek<MobileWorkspaceGitStatus>(k, source)!
          .items
          .single
          .relativePath,
      'fresh',
    );
  });

  test('Host, workspace, perspective and expiration isolate snapshots', () {
    var now = DateTime(2026, 12, 10);
    final cache = MobileGitReadCache(now: () => now);
    final source = Object();
    final k = key('history', perspective: ('all', 'topic', true));
    final snapshot = history('hello');
    cache.remember(k, source, snapshot);
    expect(
      cache.peek<MobileWorkspaceGitHistory>(
        key('history', host: 'other', perspective: k.perspective),
        source,
      ),
      isNull,
    );
    expect(
      cache.peek<MobileWorkspaceGitHistory>(
        key('history', workspace: 'other', perspective: k.perspective),
        source,
      ),
      isNull,
    );
    expect(
      cache.peek<MobileWorkspaceGitHistory>(
        key('history', perspective: ('all', 'topic', false)),
        source,
      ),
      isNull,
    );
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(snapshot));
    expect(cache.peek<MobileWorkspaceGitHistory>(k, Object()), isNull);
    cache.remember(k, source, snapshot);
    now = now.add(const Duration(minutes: 6));
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), isNull);
  });

  test('bounded entries, oversized history and memory clear cannot publish pending results', () async {
    final cache = MobileGitReadCache();
    final source = Object();
    for (var i = 0; i < MobileGitReadCache.maxEntries + 1; i++) {
      cache.remember(key('status', workspace: '$i'), source, status('file$i'));
    }
    expect(cache.length, MobileGitReadCache.maxEntries);
    expect(
      cache.peek<MobileWorkspaceGitStatus>(
        key('status', workspace: '0'),
        source,
      ),
      isNull,
    );
    final k = key('history');
    cache.remember(
      k,
      source,
      history('x' * (MobileGitReadCache.maxCodeUnits + 1)),
    );
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), isNull);
    final pending = Completer<MobileWorkspaceGitHistory>();
    final request = cache.load(k, source, () => pending.future);
    cache.clear();
    pending.complete(history('late'));
    await request;
    expect(cache.length, 0);
  });

  test('paged cache only extends an exact current base; refresh and invalidation retire it', () async {
    final cache = MobileGitReadCache();
    final source = Object();
    final k = key('history');
    final base = history('base');
    final extended = history('extended');
    cache.remember(k, source, base);
    await cache.extend(k, source, base, () async => extended);
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(extended));

    final pending = Completer<MobileWorkspaceGitHistory>();
    final late = cache.extend(k, source, extended, () => pending.future);
    final fresh = history('fresh');
    await cache.load(k, source, () async => fresh);
    pending.complete(history('old tail'));
    await late;
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(fresh));
    await cache.extend(k, source, extended, () async => history('stale base'));
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(fresh));

    final pendingRefresh = Completer<MobileWorkspaceGitHistory>();
    final refresh = cache.load(k, source, () => pendingRefresh.future);
    await cache.extend(k, source, fresh, () async => history('during refresh'));
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(fresh));
    pendingRefresh.complete(history('new head'));
    final newHead = await refresh;
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(newHead));
    final pendingPage = Completer<MobileWorkspaceGitHistory>();
    final page = cache.extend(k, source, newHead, () => pendingPage.future);
    cache.invalidateWorkspace(k.host, k.workspace);
    pendingPage.complete(history('invalidated'));
    await page;
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), isNull);
    await cache.extend(k, source, newHead, () async => extended);
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), isNull);
  });

  test(
    'same in-flight page coalesces only on exact base and request identity',
    () async {
      final cache = MobileGitReadCache();
      final source = Object();
      final k = key('history');
      final base = history('base');
      final pending = Completer<MobileWorkspaceGitHistory>();
      const page = (60, 'fingerprint', 100);
      var requests = 0;
      Future<MobileWorkspaceGitHistory> read() {
        requests++;
        return pending.future;
      }
      cache.remember(k, source, base);
      final readers = [
        for (var i = 0; i < 12; i++)
          cache.extend(k, source, base, read, pageIdentity: page),
      ];
      expect(requests, 1);
      for (final reader in readers) {
        expect(reader, same(readers.first));
      }
      final independent = history('independent');
      for (final other in [
        (source, base, (60, 'fingerprint', 50)),
        (source, base, (60, 'changed-fingerprint', 100)),
        (Object(), base, page),
        (source, history('other base'), page),
        (source, base, null),
      ]) {
        final result = await cache.extend(
          k, other.$1, other.$2, () async {
            requests++;
            return independent;
          },
          pageIdentity: other.$3,
        );
        expect(result, same(independent));
        expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(base));
      }
      expect(requests, 6);
      final extended = history('extended');
      pending.complete(extended);
      for (final result in await Future.wait(readers)) {
        expect(result, same(extended));
      }
      expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(extended));
      // Twelve readers of the same base need only one Host RPC.
    },
  );

  test('joined page failure is retryable and refresh supersedes all waiters', () async {
    final cache = MobileGitReadCache();
    final source = Object();
    final k = key('history');
    final base = history('base');
    const page = (60, 'fingerprint', 100);
    cache.remember(k, source, base);
    final failure = Completer<MobileWorkspaceGitHistory>();
    final a = cache.extend(k, source, base, () => failure.future, pageIdentity: page);
    final b = cache.extend(k, source, base, () => failure.future, pageIdentity: page);
    expect(a, same(b));
    final errors = Future.wait([
      expectLater(a, throwsStateError),
      expectLater(b, throwsStateError),
    ]);
    failure.completeError(StateError('stale cursor'));
    await errors;
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(base));
    final retry = Completer<MobileWorkspaceGitHistory>();
    final c = cache.extend(k, source, base, () => retry.future, pageIdentity: page);
    final d = cache.extend(k, source, base, () => retry.future, pageIdentity: page);
    expect(c, same(d));
    final fresh = history('fresh');
    await cache.load(k, source, () async => fresh);
    retry.complete(history('retired tail'));
    await Future.wait([c, d]);
    expect(cache.peek<MobileWorkspaceGitHistory>(k, source), same(fresh));
  });

  test('late pages cannot restore evicted, expired or replaced bases', () async {
    for (final reason in ['eviction', 'expiration', 'replacement']) {
      var now = DateTime(2026, 12, 10);
      final cache = MobileGitReadCache(now: () => now);
      final source = Object();
      final k = key('history');
      final base = history('base');
      final replacement = history('replacement');
      final pending = Completer<MobileWorkspaceGitHistory>();
      const page = (60, 'fingerprint', 100);
      cache.remember(k, source, base);
      final first = cache.extend(k, source, base, () => pending.future, pageIdentity: page);
      switch (reason) {
        case 'eviction':
          for (var i = 0; i < MobileGitReadCache.maxEntries; i++) {
            cache.remember(key('status', workspace: '$i'), source, status('file$i'));
          }
        case 'expiration':
          now = now.add(const Duration(minutes: 6));
        case 'replacement':
          cache.remember(k, source, replacement);
      }
      // A reader cannot join the old pending request after retirement.
      final local = history('independent');
      final other = cache.extend(k, source, base, () async => local, pageIdentity: page);
      expect(identical(first, other), isFalse);
      expect(await other, same(local));
      pending.complete(history('late page'));
      await first;
      expect(
        cache.peek<MobileWorkspaceGitHistory>(k, source),
        reason == 'replacement' ? same(replacement) : isNull,
      );
    }
  });

  test(
    'patch viewport is bounded and scoped by source and exact visit key',
    () {
      final cache = MobileGitReadCache();
      final source = Object();
      final first = key(
        'workingTreeViewport',
        perspective: ('tab-a', 'file.dart'),
      );
      final other = key(
        'workingTreeViewport',
        perspective: ('tab-b', 'file.dart'),
      );
      const MobileGitPatchViewport viewport = (
        mode: MobileGitPatchMode.split,
        changesOnly: true,
        query: 'search',
        match: 2,
        rowOffset: 42.5,
        horizontalOffset: 10.0,
        splitOffset: 80.0,
      );
      cache.remember(first, source, viewport);
      expect(cache.peek<MobileGitPatchViewport>(other, source), isNull);
      expect(cache.peek<MobileGitPatchViewport>(first, source), viewport);
      final MobileGitPatchViewport invalid = (
        mode: viewport.mode,
        changesOnly: true,
        query: 'x' * 1025,
        match: 2,
        rowOffset: double.infinity,
        horizontalOffset: 0.0,
        splitOffset: 0.0,
      );
      cache.remember(first, source, invalid);
      expect(cache.peek<MobileGitPatchViewport>(first, source), isNull);
      cache.remember(first, source, viewport);
      expect(cache.peek<MobileGitPatchViewport>(first, Object()), isNull);
    },
  );

  test('verified identical graph rows retain identity but permissions and metadata are fresh', () {
    final previous = history('same', checkout: true);
    final fresh = history('same');
    final result = reuseMobileGitHistoryRows(previous, fresh);
    expect(result.commits, same(previous.commits));
    expect(result.checkoutSupported, isFalse);
    final changed = history('changed');
    expect(reuseMobileGitHistoryRows(previous, changed), same(changed));
  });
}
