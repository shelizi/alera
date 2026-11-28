import 'dart:async';

import 'package:alera/src/features/workbench/application/workspace_explorer_directory_read_batch.dart';
import 'package:flutter_test/flutter_test.dart';

WorkspaceExplorerDirectoryReadKey key({
  int generation = 0,
  String workspacePath = '/repo',
  String relativePath = 'src',
  bool hideIgnored = true,
  bool hideHidden = true,
}) => (
  generation: generation,
  workspacePath: workspacePath,
  relativePath: relativePath,
  hideIgnored: hideIgnored,
  hideHidden: hideHidden,
);

void main() {
  test(
    '1000 synchronous requests share exactly one listing and publication',
    () async {
      final batch = WorkspaceExplorerDirectoryReadBatch();
      var reads = 0;
      var published = 0;
      final gate = Completer<void>();
      Future<void> read() async {
        reads++;
        await gate.future;
        published++;
      }

      final requests = [
        for (var i = 0; i < 1000; i++) batch.request(key(), read),
      ];
      expect(
        requests.every((future) => identical(future, requests.first)),
        isTrue,
      );
      expect(reads, 0);
      await Future<void>.delayed(Duration.zero);
      expect(reads, 1);
      expect(published, 0);
      gate.complete();
      await Future.wait(requests);
      expect(published, 1);

      await batch.request(key(), read);
      expect(reads, 2);
      expect(published, 2);
    },
  );

  test(
    'later requests do not join or wait for already-dispatched reads',
    () async {
      final batch = WorkspaceExplorerDirectoryReadBatch();
      final blocked = Completer<void>();
      var reads = 0;
      final old = batch.request(key(), () async {
        reads++;
        await blocked.future;
      });
      await Future<void>.delayed(Duration.zero);
      expect(reads, 1);
      final latest = batch.request(key(), () async {
        reads++;
      });
      final same = batch.request(key(), () async {
        fail('must share latest');
      });
      expect(identical(same, latest), isTrue);
      await latest;
      expect(reads, 2);
      expect(blocked.isCompleted, isFalse);
      blocked.complete();
      await old;
    },
  );

  test(
    'workspace generation, path and listing flags isolate batches',
    () async {
      final batch = WorkspaceExplorerDirectoryReadBatch();
      final keys = [
        key(),
        key(generation: 1),
        key(workspacePath: '/another'),
        key(relativePath: 'test'),
        key(hideIgnored: false),
        key(hideHidden: false),
      ];
      final calls = <WorkspaceExplorerDirectoryReadKey>[];
      final requests = [
        for (final item in keys) ...[
          batch.request(item, () async {
            calls.add(item);
          }),
          batch.request(item, () async {
            fail('duplicate read');
          }),
        ],
      ];
      await Future.wait(requests);
      expect(calls, keys);
    },
  );

  test(
    'clear cancels queued work without affecting a fresh identical key',
    () async {
      final batch = WorkspaceExplorerDirectoryReadBatch();
      final old = batch.request(key(), () async {
        fail('retired read');
      });
      batch.clear();
      var reads = 0;
      final next = batch.request(key(), () async {
        reads++;
      });
      await Future.wait([old, next]);
      expect(reads, 1);
    },
  );

  test(
    'errors propagate to shared callers and do not poison future reads',
    () async {
      final batch = WorkspaceExplorerDirectoryReadBatch();
      final first = batch.request(key(), () => throw StateError('failed'));
      final second = batch.request(key(), () async {
        fail('duplicate read');
      });
      await Future.wait([
        expectLater(first, throwsStateError),
        expectLater(second, throwsStateError),
      ]);
      var recovered = false;
      await batch.request(key(), () async {
        recovered = true;
      });
      expect(recovered, isTrue);
    },
  );
}
