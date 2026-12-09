import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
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
