import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_search.dart';
import 'package:flutter_test/flutter_test.dart';

const _scope = ('host', 'workspace', false);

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

Future<List<String>> _drain(MobileWorkspaceFilenameSearch search) async {
  final paths = <String>[];
  while (search.hasMore) {
    paths.addAll(
      (await search.next(isCurrent: () => true))
          .map((entry) => entry.relativePath),
    );
  }
  return paths;
}

void main() {
  test(
    'warm refined query skips nonmatching directories and verifies matches',
    () async {
      final cache = MobileWorkspaceFilenameCache(now: () => Duration.zero);
      final source = Object();
      final tree = {
        '': [for (var i = 0; i < 100; i++) _entry('folder$i', directory: true)],
        for (var i = 0; i < 100; i++)
          'folder$i': [
            _entry('folder$i/readme.md'),
            _entry('folder$i/notes.txt'),
            if (i == 27 || i == 83) _entry('folder$i/Target$i.dart'),
          ],
      };
      final reads = <(String, int)>[];
      MobileWorkspaceFilenameSearch search(String query) =>
          MobileWorkspaceFilenameSearch(
            query,
            cache: cache.session(_scope, source),
            read: (path, offset, limit) async {
              reads.add((path, offset));
              return _page(tree[path]!, offset, limit);
            },
          );
      final cold = await _drain(search('target'));
      expect(cold, ['folder27/Target27.dart', 'folder83/Target83.dart']);
      expect(reads, hasLength(101));
      expect(
        cache.preview(_scope, source, 'targ').map((e) => e.relativePath),
        unorderedEquals(cold),
      );
      reads.clear();
      final warm = search('targ');
      expect(await _drain(warm), cold);
      expect(reads, [('folder27', 0), ('folder83', 0)]);
      expect(warm.cachedDirectories, 99);
      // Cached candidates are not trusted: a fresh read removes a stale hit.
      tree['folder27']!.removeLast();
      reads.clear();
      expect(await _drain(search('target')), ['folder83/Target83.dart']);
      expect(reads, [('folder27', 0), ('folder83', 0)]);
    },
  );

  test('a partial listing cannot skip a later matching page', () async {
    final source = Object();
    final cache = MobileWorkspaceFilenameCache();
    final entries = [
      for (var i = 0; i < 100; i++) _entry('first$i.txt'),
      _entry('needle.txt'),
    ];
    final reads = <int>[];
    MobileWorkspaceFilenameSearch search(String query) =>
        MobileWorkspaceFilenameSearch(
          query,
          cache: cache.session(_scope, source),
          read: (_, offset, limit) async {
            reads.add(offset);
            return _page(entries, offset, limit);
          },
        );
    final partial = search('first');
    expect(await partial.next(isCurrent: () => true), hasLength(50));
    expect(cache.directoryCount, 0);
    reads.clear();
    expect(await _drain(search('needle')), ['needle.txt']);
    expect(reads, [0, 100]);
    expect(cache.directoryCount, 1);
  });

  test('expiry is measured from fresh read, not cache access', () {
    var now = Duration.zero;
    final cache = MobileWorkspaceFilenameCache(now: () => now);
    final source = Object();
    final session = cache.session(_scope, source);
    session.record('', [_entry('needle.txt')]);
    now = const Duration(seconds: 19);
    expect(cache.preview(_scope, source, 'needle'), hasLength(1));
    expect(session.nonmatchingDirectory('', 'other'), hasLength(1));
    now = const Duration(seconds: 20);
    expect(cache.preview(_scope, source, 'needle'), isEmpty);
    expect(session.nonmatchingDirectory('', 'other'), isNull);
    expect(cache.directoryCount, 0);
  });

  test(
    'cache is isolated by Host identity, workspace and hidden-file mode',
    () {
      final source = Object();
      final cache = MobileWorkspaceFilenameCache();
      cache.session(_scope, source).record('', [_entry('needle.txt')]);
      expect(
        cache.preview(('host', 'other', false), source, 'needle'),
        isEmpty,
      );
      expect(
        cache.preview(('host', 'workspace', true), source, 'needle'),
        isEmpty,
      );
      expect(
        cache.preview(('other', 'workspace', false), source, 'needle'),
        isEmpty,
      );
      expect(cache.preview(_scope, Object(), 'needle'), isEmpty);
      expect(cache.preview(_scope, source, 'needle'), isEmpty);
    },
  );

  test('invalidation and memory-pressure clear block stale session writes', () {
    final source = Object();
    final cache = MobileWorkspaceFilenameCache();
    final old = cache.session(_scope, source);
    old.record('', [_entry('needle.txt')]);
    cache.invalidateWorkspace('host', 'workspace');
    old.record('', [_entry('old.txt')]);
    expect(old.nonmatchingDirectory('', 'unmatched'), isNull);
    expect(cache.directoryCount, 0);
    final current = cache.session(_scope, source);
    current.record('', [_entry('new.txt')]);
    expect(cache.preview(_scope, source, 'new'), hasLength(1));
    cache.clear();
    current.record('', [_entry('late.txt')]);
    expect(cache.directoryCount, 0);
    expect(cache.entryCount, 0);
    expect(cache.codeUnits, 0);
  });

  test('directory and entry budgets evict old snapshots; invalid paths are rejected', () {
    final source = Object();
    final cache = MobileWorkspaceFilenameCache();
    final session = cache.session(_scope, source);
    for (var i = 0; i < 150; i++) {
      session.record('dir$i', [_entry('dir$i/file.txt')]);
    }
    expect(cache.directoryCount, MobileWorkspaceFilenameCache.maxDirectories);
    expect(session.nonmatchingDirectory('dir0', 'needle'), isNull);
    expect(session.nonmatchingDirectory('dir149', 'needle'), hasLength(1));
    session.record('bad', [_entry('other/file.txt')]);
    expect(session.nonmatchingDirectory('bad', 'needle'), isNull);
    for (var i = 0; i < 10; i++) {
      session.record('large$i', [
        for (var j = 0; j < 1000; j++) _entry('large$i/file$j.txt'),
      ]);
    }
    expect(
      cache.entryCount,
      lessThanOrEqualTo(MobileWorkspaceFilenameCache.maxEntries),
    );
    expect(
      cache.codeUnits,
      lessThanOrEqualTo(MobileWorkspaceFilenameCache.maxCodeUnits),
    );
    session.record('oversized', [
      for (
        var j = 0;
        j <= MobileWorkspaceFilenameCache.maxDirectoryEntries;
        j++
      )
        _entry('oversized/file$j.txt'),
    ]);
    expect(session.nonmatchingDirectory('oversized', 'needle'), isNull);
    expect(cache.preview(_scope, source, 'file'), hasLength(50));
  });

  test(
    'overlapping page reads coalesce and invalidation detaches old requests',
    () async {
      final source = Object();
      final cache = MobileWorkspaceFilenameCache();
      final gate = Completer<MobileWorkspaceDirectoryPage>();
      var calls = 0;
      Future<MobileWorkspaceDirectoryPage> delayed() {
        calls++;
        return gate.future;
      }

      final first = cache.session(_scope, source);
      final second = cache.session(_scope, source);
      final one = first.readPage('', 0, 100, delayed);
      final two = second.readPage('', 0, 100, delayed);
      expect(calls, 1);
      cache.invalidateWorkspace('host', 'workspace');
      final latest = cache.session(_scope, source);
      final three = latest.readPage('', 0, 100, () async {
        calls++;
        return _page([_entry('new.txt')], 0, 100);
      });
      expect(calls, 2);
      expect((await three).items.single.name, 'new.txt');
      gate.complete(_page([_entry('old.txt')], 0, 100));
      expect((await one).items.single.name, 'old.txt');
      expect((await two).items.single.name, 'old.txt');
      first.record('', (await one).items);
      expect(cache.preview(_scope, source, 'old'), isEmpty);
    },
  );

  test(
    'workspace invalidation preserves unrelated sessions and pending reads',
    () async {
      final source = Object();
      final cache = MobileWorkspaceFilenameCache();
      const other = ('host', 'other-workspace', false);
      const hidden = ('host', 'workspace', true);
      final original = cache.session(_scope, source);
      final hiddenSession = cache.session(hidden, source);
      final unaffected = cache.session(other, source);
      original.record('', [_entry('old.txt')]);
      hiddenSession.record('', [_entry('hidden.txt')]);
      unaffected.record('', [_entry('retained.txt')]);
      final gate = Completer<MobileWorkspaceDirectoryPage>();
      var calls = 0;
      Future<MobileWorkspaceDirectoryPage> read() {
        calls++;
        return gate.future;
      }

      final first = unaffected.readPage('', 0, 100, read);
      cache.invalidateWorkspace('host', 'workspace');
      final second = cache.session(other, source).readPage('', 0, 100, read);
      expect(calls, 1);
      expect(cache.preview(_scope, source, 'old'), isEmpty);
      expect(cache.preview(hidden, source, 'hidden'), isEmpty);
      expect(cache.preview(other, source, 'retained'), hasLength(1));
      gate.complete(_page([_entry('updated.txt')], 0, 100));
      final result = await first;
      expect((await second).items.single.name, 'updated.txt');
      unaffected.record('', result.items);
      original.record('', [_entry('late.txt')]);
      hiddenSession.record('', [_entry('late-hidden.txt')]);
      expect(cache.preview(other, source, 'updated'), hasLength(1));
      expect(cache.preview(_scope, source, 'late'), isEmpty);
      expect(cache.preview(hidden, source, 'late'), isEmpty);
    },
  );

  test('preview does not reverse the directory LRU order', () {
    final source = Object();
    final cache = MobileWorkspaceFilenameCache();
    final session = cache.session(_scope, source);
    for (var i = 0; i < MobileWorkspaceFilenameCache.maxDirectories; i++) {
      session.record('dir$i', [_entry('dir$i/file.txt')]);
    }
    expect(cache.preview(_scope, source, 'no-match'), isEmpty);
    session.record('new', [_entry('new/file.txt')]);
    expect(session.nonmatchingDirectory('dir0', 'no-match'), isNull);
    expect(session.nonmatchingDirectory('dir1', 'no-match'), hasLength(1));
    expect(session.nonmatchingDirectory('dir127', 'no-match'), hasLength(1));
  });

  test('evicted workspace tokens cannot revive a stale session', () {
    final source = Object();
    final cache = MobileWorkspaceFilenameCache();
    final old = cache.session(_scope, source);
    for (var i = 0; i < MobileWorkspaceFilenameCache.maxWorkspaceTokens; i++) {
      cache.session(('host', 'other$i', false), source);
    }
    final current = cache.session(_scope, source);
    current.record('', [_entry('fresh.txt')]);
    old.record('', [_entry('late.txt')]);
    expect(cache.preview(_scope, source, 'fresh'), hasLength(1));
    expect(cache.preview(_scope, source, 'late'), isEmpty);
  });

  test(
    'known deep matches jump ahead of cold siblings without losing new hits',
    () async {
      final source = Object();
      final cache = MobileWorkspaceFilenameCache();
      final tree = {
        '': [
          for (var i = 0; i < 60; i++) _entry('cold$i', directory: true),
          _entry('known', directory: true),
          for (var i = 60; i < 120; i++) _entry('cold$i', directory: true),
        ],
        for (var i = 0; i < 120; i++)
          'cold$i': [if (i == 119) _entry('cold$i/needle-new.txt')],
        'known': [_entry('known/deep', directory: true)],
        'known/deep': [
          const MobileWorkspaceDirectoryEntry(
            name: 'needle.txt',
            relativePath: 'known/deep/needle.txt',
            isDirectory: false,
            sizeBytes: 99,
          ),
        ],
      };
      final reads = <(String, int)>[];
      Future<MobileWorkspaceDirectoryPage> read(
        String path,
        int offset,
        int limit,
      ) async {
        reads.add((path, offset));
        return _page(tree[path]!, offset, limit);
      }

      final cold = MobileWorkspaceFilenameSearch(
        'needle',
        read: read,
        maxConcurrentReads: 1,
      );
      var first = <MobileWorkspaceDirectoryEntry>[];
      while (first.isEmpty && cold.hasMore) {
        first = await cold.next(isCurrent: () => true);
      }
      expect(first.single.relativePath, 'cold119/needle-new.txt');
      expect(reads, hasLength(123));
      reads.clear();
      // Only a deep directory is cached; root and siblings must be read.
      final session = cache.session(_scope, source);
      session.record('known/deep', [_entry('known/deep/needle.txt')]);
      final warm = MobileWorkspaceFilenameSearch(
        'needle',
        read: read,
        cache: session,
      );
      first = await warm.next(isCurrent: () => true);
      expect(first.single.relativePath, 'known/deep/needle.txt');
      expect(
        first.single.sizeBytes,
        99,
      ); // Fresh Host metadata, not cached size.
      expect(reads, [('', 0), ('', 100), ('known', 0), ('known/deep', 0)]);
      expect(await _drain(warm), ['cold119/needle-new.txt']);
      expect(reads.toSet(), hasLength(reads.length));
    },
  );

  test(
    'cached orphan never bypasses traversal of reachable ancestors',
    () async {
      final source = Object();
      final cache = MobileWorkspaceFilenameCache();
      final session = cache.session(_scope, source);
      session.record('gone/deep', [_entry('gone/deep/needle.txt')]);
      final reads = <String>[];
      final search = MobileWorkspaceFilenameSearch(
        'needle',
        cache: session,
        read: (path, offset, limit) async {
          reads.add(path);
          expect(path, '');
          return _page([_entry('needle-new.txt')], offset, limit);
        },
      );
      expect(await _drain(search), ['needle-new.txt']);
      expect(reads, ['']);
    },
  );

  test(
    'preferred directory finishes pagination before another branch',
    () async {
      final source = Object();
      final cache = MobileWorkspaceFilenameCache();
      final session = cache.session(_scope, source);
      session.record('branch', [_entry('branch/needle0.txt')]);
      final tree = {
        '': [
          _entry('other', directory: true),
          _entry('branch', directory: true),
        ],
        'branch': [
          _entry('branch/needle0.txt'),
          for (var i = 0; i < 99; i++) _entry('branch/file$i.txt'),
          _entry('branch/needle1.txt'),
        ],
        'other': [_entry('other/needle2.txt')],
      };
      final reads = <(String, int)>[];
      final search = MobileWorkspaceFilenameSearch(
        'needle',
        cache: session,
        read: (path, offset, limit) async {
          reads.add((path, offset));
          return _page(tree[path]!, offset, limit);
        },
      );
      expect(await _drain(search), [
        'branch/needle0.txt',
        'branch/needle1.txt',
        'other/needle2.txt',
      ]);
      expect(reads, [('', 0), ('branch', 0), ('branch', 100), ('other', 0)]);
    },
  );

  test('failed coalesced read does not poison later attempts', () async {
    final source = Object();
    final cache = MobileWorkspaceFilenameCache();
    final session = cache.session(_scope, source);
    await expectLater(
      session.readPage('', 0, 100, () async {
        throw StateError('offline');
      }),
      throwsStateError,
    );
    final page = await session.readPage(
      '',
      0,
      100,
      () async => _page([_entry('recovered.txt')], 0, 100),
    );
    expect(page.items.single.name, 'recovered.txt');
  });
}
