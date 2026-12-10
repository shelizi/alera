import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_search.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceDirectoryEntry _entry(String path, {bool directory = false}) =>
    MobileWorkspaceDirectoryEntry(
      name: path.split('/').last,
      relativePath: path,
      isDirectory: directory,
      sizeBytes: directory ? 0 : 5,
    );

MobileWorkspaceDirectoryPage _page(
  List<MobileWorkspaceDirectoryEntry> entries,
  int offset,
  int limit,
) {
  final items = entries.skip(offset).take(limit).toList();
  return MobileWorkspaceDirectoryPage(
    items: items,
    nextOffset: offset + items.length,
    hasMore: offset + items.length < entries.length,
  );
}

void main() {
  test(
    'finds nested filenames beyond the first 100 and pages every match',
    () async {
      final requests = <(String, int)>[];
      final tree = {
        '': [_entry('src', directory: true), _entry('other.txt')],
        'src': [_entry('src/sub', directory: true)],
        'src/sub': [
          for (var i = 0; i < 105; i++) _entry('src/sub/item$i.bin'),
          for (var i = 0; i < 135; i++) _entry('src/sub/Target$i.txt'),
        ],
      };
      final search = MobileWorkspaceFilenameSearch(
        'target',
        read: (path, offset, limit) async {
          requests.add((path, offset));
          return _page(tree[path]!, offset, limit);
        },
      );
      final first = await search.next(isCurrent: () => true);
      expect(first, hasLength(50));
      expect(search.hasMore, isTrue);
      expect(requests, [('', 0), ('src', 0), ('src/sub', 0), ('src/sub', 100)]);
      final all = [...first];
      while (search.hasMore) {
        final next = await search.next(isCurrent: () => true);
        expect(next.length, lessThanOrEqualTo(50));
        all.addAll(next);
      }
      expect(all, hasLength(135));
      expect(all.map((item) => item.relativePath).toSet(), hasLength(135));
      expect(requests.last, ('src/sub', 200));
    },
  );

  test('returns the first match without scanning remaining folders', () async {
    final requests = <String>[];
    final search = MobileWorkspaceFilenameSearch(
      'needle',
      read: (path, offset, limit) async {
        requests.add(path);
        return _page(
          path.isEmpty
              ? [_entry('needle.txt'), _entry('child', directory: true)]
              : [_entry('child/needle.txt')],
          offset,
          limit,
        );
      },
    );
    expect(
      (await search.next(isCurrent: () => true)).single.relativePath,
      'needle.txt',
    );
    expect(requests, ['']);
    expect(search.hasMore, isTrue);
    expect(
      (await search.next(isCurrent: () => true)).single.relativePath,
      'child/needle.txt',
    );
  });

  test('a bounded empty scan retains the traversal cursor', () async {
    var calls = 0;
    final search = MobileWorkspaceFilenameSearch(
      'needle',
      read: (path, offset, limit) async {
        calls++;
        return _page(
          path.isEmpty
              ? [_entry('child', directory: true)]
              : [_entry('child/needle.txt')],
          offset,
          limit,
        );
      },
    );
    expect(await search.next(isCurrent: () => true, pageBudget: 1), isEmpty);
    expect(calls, 1);
    expect(search.hasMore, isTrue);
    expect(
      (await search.next(
        isCurrent: () => true,
        pageBudget: 1,
      )).single.relativePath,
      'child/needle.txt',
    );
    expect(search.hasMore, isFalse);
  });

  test('stale query or Host cannot publish an in-flight page', () async {
    final pending = Completer<MobileWorkspaceDirectoryPage>();
    var current = true;
    final search = MobileWorkspaceFilenameSearch(
      'needle',
      read: (_, _, _) => pending.future,
    );
    final result = search.next(isCurrent: () => current);
    current = false;
    pending.complete(_page([_entry('needle.txt')], 0, 100));
    expect(await result, isEmpty);
    expect(search.hasMore, isTrue);
  });

  test(
    'rejects a foreign path rather than exposing it to file actions',
    () async {
      final search = MobileWorkspaceFilenameSearch(
        'needle',
        read: (_, _, _) async => _page([_entry('outside/needle.txt')], 0, 100),
      );
      await expectLater(
        search.next(isCurrent: () => true),
        throwsFormatException,
      );
    },
  );

  test(
    'bounded concurrency reduces simulated network rounds without extra scans',
    () async {
      Future<(int, int, int, List<String>)> measure(int concurrency) async {
        final pending = <(String, Completer<MobileWorkspaceDirectoryPage>)>[];
        var calls = 0;
        var peak = 0;
        var rounds = 0;
        final search = MobileWorkspaceFilenameSearch(
          'needle',
          maxConcurrentReads: concurrency,
          read: (path, offset, limit) {
            calls++;
            expect(offset, 0);
            final gate = Completer<MobileWorkspaceDirectoryPage>();
            pending.add((path, gate));
            if (pending.length > peak) peak = pending.length;
            return gate.future;
          },
        );
        final found = <String>[];
        var done = false;
        final drain = () async {
          while (search.hasMore) {
            found.addAll(
              (await search.next(isCurrent: () => true))
                  .map((entry) => entry.relativePath),
            );
          }
          done = true;
        }();
        while (!done) {
          await Future<void>.delayed(Duration.zero);
          if (done) break;
          expect(pending, isNotEmpty);
          expect(rounds, lessThan(30));
          rounds++;
          final wave = pending.toList();
          pending.clear();
          for (final (path, gate) in wave) {
            gate.complete(
              _page(
                path.isEmpty
                    ? [
                        for (var i = 0; i < 24; i++)
                          _entry('dir$i', directory: true),
                      ]
                    : path == 'dir23'
                    ? [_entry('dir23/needle.txt')]
                    : [],
                0,
                100,
              ),
            );
          }
        }
        await drain;
        return (rounds, calls, peak, found);
      }

      final sequential = await measure(1);
      final parallel = await measure(4);
      expect(sequential.$1, 25);
      expect(sequential.$2, 25);
      expect(sequential.$3, 1);
      expect(sequential.$4, ['dir23/needle.txt']);
      expect(parallel.$1, 8);
      expect(parallel.$2, 25);
      expect(parallel.$3, 4);
      expect(parallel.$4, sequential.$4);
    },
  );

  test(
    'first matching page returns while slower siblings remain in flight',
    () async {
      final reads = <String>[];
      final gates = {
        for (final path in ['a', 'b', 'c', 'd'])
          path: Completer<MobileWorkspaceDirectoryPage>(),
      };
      final search = MobileWorkspaceFilenameSearch(
        'needle',
        read: (path, offset, limit) async {
          reads.add(path);
          if (path.isEmpty) {
            return _page(
              gates.keys.map((name) => _entry(name, directory: true)).toList(),
              offset,
              limit,
            );
          }
          return gates[path]!.future;
        },
      );
      var returned = false;
      final first = search.next(isCurrent: () => true).then((items) {
        returned = true;
        return items;
      });
      await Future<void>.delayed(Duration.zero);
      expect(reads, ['', 'a', 'b', 'c', 'd']);
      gates['a']!.complete(_page([_entry('a/needle.txt')], 0, 100));
      await Future<void>.delayed(Duration.zero);
      expect(returned, isTrue);
      expect((await first).single.relativePath, 'a/needle.txt');
      gates['b']!.complete(_page([_entry('b/needle.txt')], 0, 100));
      gates['c']!.complete(_page([], 0, 100));
      gates['d']!.complete(_page([_entry('d/needle.txt')], 0, 100));
      final rest = <String>[];
      while (search.hasMore) {
        rest.addAll(
          (await search.next(isCurrent: () => true)).map((e) => e.relativePath),
        );
      }
      expect(rest, ['b/needle.txt', 'd/needle.txt']);
      expect(reads, ['', 'a', 'b', 'c', 'd']);
    },
  );

  test(
    'stale parallel search ignores late failures and launches no further reads',
    () async {
      var current = true;
      final reads = <String>[];
      final gates = {
        for (final path in ['a', 'b', 'c', 'd'])
          path: Completer<MobileWorkspaceDirectoryPage>(),
      };
      final search = MobileWorkspaceFilenameSearch(
        'needle',
        read: (path, offset, limit) async {
          reads.add(path);
          if (path.isEmpty) {
            return _page(
              [
                ...gates.keys.map((name) => _entry(name, directory: true)),
                _entry('later', directory: true),
              ],
              offset,
              limit,
            );
          }
          return gates[path]!.future;
        },
      );
      final result = search.next(isCurrent: () => current);
      await Future<void>.delayed(Duration.zero);
      expect(reads, ['', 'a', 'b', 'c', 'd']);
      current = false;
      gates['b']!.completeError(StateError('old Host disconnected'));
      gates['a']!.complete(_page([_entry('a/needle.txt')], 0, 100));
      expect(await result, isEmpty);
      gates['c']!.completeError(StateError('stale request'));
      gates['d']!.complete(_page([_entry('d/needle.txt')], 0, 100));
      await Future<void>.delayed(Duration.zero);
      expect(reads, ['', 'a', 'b', 'c', 'd']);
      expect(await search.next(isCurrent: () => current), isEmpty);
    },
  );

  test('rejects a duplicate entry on a later directory page', () async {
    final search = MobileWorkspaceFilenameSearch(
      'needle',
      read: (_, offset, _) async => MobileWorkspaceDirectoryPage(
        items: [_entry('needle.txt')],
        nextOffset: offset + 1,
        hasMore: offset == 0,
      ),
    );
    expect(await search.next(isCurrent: () => true), hasLength(1));
    await expectLater(
      search.next(isCurrent: () => true),
      throwsFormatException,
    );
  });
}
