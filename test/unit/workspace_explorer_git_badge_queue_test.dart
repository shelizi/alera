import 'dart:async';

import 'package:alera/src/features/workbench/application/workspace_explorer_git_badge_queue.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> flush() => Future<void>.delayed(Duration.zero);

void main() {
  test(
    '1000 notifications retain one latest directory and one waiter',
    () async {
      final gate = Completer<void>();
      final applied = <int>[];
      final queue = WorkspaceExplorerGitBadgeQueue(
        reconcileAll: () async => fail('unexpected full reconciliation'),
      );
      for (var i = 0; i < 1000; i++) {
        queue.enqueue('src', gate.future, () async => applied.add(i));
      }
      expect(queue.pendingDirectoryCount, 1);
      expect(queue.waitingScanCount, 1);
      expect(applied, isEmpty);
      gate.complete();
      await flush();
      expect(applied, [999]);
      expect(queue.pendingDirectoryCount, 0);
      expect(queue.waitingScanCount, 0);
    },
  );

  test('a trailing scan supersedes older data for the same path', () async {
    final first = Completer<void>();
    final trailing = Completer<void>();
    final applied = <String>[];
    final queue = WorkspaceExplorerGitBadgeQueue(
      reconcileAll: () async => fail('unexpected full reconciliation'),
    );
    queue.enqueue('src', first.future, () async => applied.add('old'));
    queue.enqueue('test', first.future, () async => applied.add('test'));
    queue.enqueue('src', trailing.future, () async => applied.add('new'));
    expect(queue.waitingScanCount, 2);
    first.complete();
    await flush();
    expect(applied, ['test']);
    trailing.complete();
    await flush();
    expect(applied, ['test', 'new']);
  });

  test('capacity overflow recovers once after both scans finish', () async {
    final first = Completer<void>();
    final trailing = Completer<void>();
    var fullReads = 0;
    final queue = WorkspaceExplorerGitBadgeQueue(
      maxPendingDirectories: 2,
      reconcileAll: () async {
        fullReads++;
      },
    );
    for (var i = 0; i < 500; i++) {
      queue.enqueue(
        'dir$i',
        i == 0 ? first.future : trailing.future,
        () async => fail('overflow must release retained listings'),
      );
    }
    expect(queue.pendingDirectoryCount, 0);
    expect(queue.waitingScanCount, 2);
    first.complete();
    await flush();
    expect(fullReads, 0);
    trailing.complete();
    await flush();
    expect(fullReads, 1);
    queue.enqueue('src', Future<void>.value(), () async {});
    await flush();
    expect(fullReads, 1);
  });

  test('removed directories and retired workspace cannot publish', () async {
    final old = Completer<void>();
    final next = Completer<void>();
    final applied = <String>[];
    final queue = WorkspaceExplorerGitBadgeQueue(
      reconcileAll: () async => fail('unexpected full reconciliation'),
    );
    queue.enqueue('src', old.future, () async => applied.add('retired'));
    queue.clear();
    queue.enqueue('src', next.future, () async => applied.add('current'));
    queue.enqueue('gone', next.future, () async => applied.add('removed'));
    queue.remove('gone');
    old.complete();
    await flush();
    expect(applied, isEmpty);
    expect(queue.pendingDirectoryCount, 1);
    next.complete();
    await flush();
    expect(applied, ['current']);
  });

  test('slow reconciliation does not accumulate callbacks', () async {
    final scan = Completer<void>();
    final slow = Completer<void>();
    final applied = <int>[];
    final queue = WorkspaceExplorerGitBadgeQueue(
      reconcileAll: () async => fail('unexpected full reconciliation'),
    );
    queue.enqueue('src', scan.future, () async {
      await slow.future;
      applied.add(0);
    });
    scan.complete();
    await flush();
    final trailing = Completer<void>();
    for (var i = 1; i <= 1000; i++) {
      queue.enqueue('src', trailing.future, () async => applied.add(i));
    }
    expect(queue.pendingDirectoryCount, 1);
    trailing.complete();
    await flush();
    expect(applied, isEmpty);
    slow.complete();
    await flush();
    expect(applied, [0, 1000]);
  });
}
