import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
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
