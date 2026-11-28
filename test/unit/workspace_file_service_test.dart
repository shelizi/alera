import 'dart:async';
import 'dart:collection';

import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/shared/infra/git/git_explorer_status.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('WorkspaceFileService quick open session recovery', () {
    test(
      'reindexes and retries when a cached native session was evicted',
      () async {
        final service = _ExpiringQuickOpenFileService();
        addTearDown(service.dispose);

        final matches = await service.searchQuickOpenCached(
          workspacePath: '/repo/alera',
          excludedDirectories: const <String>['node_modules'],
          query: 'main',
          includeGitignored: true,
        );

        expect(matches.map((match) => match.relativePath), <String>[
          'lib/main.dart',
        ]);
        expect(service.startedSessionIds, <String>['session-1', 'session-2']);
        expect(service.searchedSessionIds, <String>['session-1', 'session-2']);
        expect(service.includeGitignoredRequests, <bool>[true, true]);
        expect(
          service
              .peekQuickOpenMatches(
                workspacePath: '/repo/alera',
                excludedDirectories: const <String>['node_modules'],
                query: 'main',
                includeGitignored: true,
              )
              ?.single
              .relativePath,
          'lib/main.dart',
        );
      },
    );

    test('does not hide unrelated workspace file errors', () async {
      final service = _ExpiringQuickOpenFileService(
        firstSearchError: const native.WorkspaceFileError(
          kind: native.WorkspaceFileErrorKind.io,
          context: 'index read failed',
        ),
      );
      addTearDown(service.dispose);

      await expectLater(
        service.searchQuickOpenCached(
          workspacePath: '/repo/alera',
          excludedDirectories: const <String>[],
          query: '',
          includeGitignored: false,
        ),
        throwsA(
          isA<native.WorkspaceFileError>().having(
            (error) => error.context,
            'context',
            'index read failed',
          ),
        ),
      );
      expect(service.startedSessionIds, <String>['session-1']);
    });

    testWidgets('refreshes the cached index and notifies active filters', (
      tester,
    ) async {
      final service = _RefreshingQuickOpenFileService();
      addTearDown(service.dispose);
      final updates = <String>[];
      final subscription = service.quickOpenRefreshes.listen(updates.add);
      addTearDown(subscription.cancel);

      final initial = await service.searchQuickOpenCached(
        workspacePath: '/repo/alera',
        excludedDirectories: const <String>[],
        query: 'new_file',
        includeGitignored: false,
      );
      expect(initial, isEmpty);

      service.files.add('src/new_file.dart');
      service.scheduleQuickOpenFilterRefresh(workspacePath: '/repo/alera');
      service.scheduleQuickOpenFilterRefresh(workspacePath: '/repo/alera');
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump();

      expect(service.startedSessionIds, <String>['index-1', 'index-2']);
      expect(updates, <String>['/repo/alera']);
      final refreshed = service.peekQuickOpenMatches(
        workspacePath: '/repo/alera',
        excludedDirectories: const <String>[],
        query: 'new_file',
        includeGitignored: false,
      );
      expect(refreshed?.single.relativePath, 'src/new_file.dart');
    });
  });

  testWidgets(
    'on-demand filters reuse queued and recently reconciled snapshots',
    (tester) async {
      final service = _RefreshingQuickOpenFileService()..files.add('main.dart');
      addTearDown(service.dispose);
      const path = '/repo';
      await service.searchQuickOpenCached(
        workspacePath: path,
        excludedDirectories: const [],
        query: 'main',
        includeGitignored: false,
      );
      service.files.add('new-main.dart');
      service.scheduleQuickOpenRefresh(
        workspacePath: path,
        debounce: Duration.zero,
      );
      // A filter request must not postpone a queued immediate reconciliation.
      for (var n = 0; n < 20; n++) {
        service.scheduleQuickOpenFilterRefresh(workspacePath: path);
      }
      await tester.pump(const Duration(milliseconds: 1));
      await tester.pump();
      expect(service.startedSessionIds, ['index-1', 'index-2']);
      expect(
        service.peekQuickOpenMatches(
          workspacePath: path,
          excludedDirectories: const [],
          query: 'main',
          includeGitignored: false,
        ),
        hasLength(2),
      );
      for (var n = 0; n < 20; n++) {
        service.scheduleQuickOpenFilterRefresh(workspacePath: path);
      }
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump();
      expect(
        service.startedSessionIds,
        hasLength(2),
        reason: 'successful reconciliation is fresh',
      );
      // An explicit/watcher refresh still takes precedence over freshness.
      service.files.add('another-main.dart');
      service.scheduleQuickOpenRefresh(
        workspacePath: path,
        debounce: Duration.zero,
      );
      await tester.pump(const Duration(milliseconds: 1));
      await tester.pump();
      expect(service.startedSessionIds, hasLength(3));
      expect(
        service.peekQuickOpenMatches(
          workspacePath: path,
          excludedDirectories: const [],
          query: 'main',
          includeGitignored: false,
        ),
        hasLength(3),
      );
    },
  );

  testWidgets(
    'provisional incremental index is fully reconciled without further events',
    (tester) async {
      final service = _RefreshingQuickOpenFileService()
        ..files.add('src/main.dart');
      addTearDown(service.dispose);
      const path = '/repo';
      Future<List<native.WorkspaceQuickOpenMatch>> search() =>
          service.searchQuickOpenCached(
            workspacePath: path,
            excludedDirectories: const [],
            query: 'main',
            includeGitignored: false,
          );
      await search();
      service.files.add('src/new-main.dart');
      service.scheduleQuickOpenRefresh(
        workspacePath: path,
        debounce: Duration.zero,
        allowIncremental: true,
      );
      await tester.pump(const Duration(milliseconds: 1));
      await tester.pump();
      expect(service.incrementalPreviousIds, ['index-1']);
      expect(await search(), hasLength(2));
      // Another delta does not postpone the original full deadline.
      await tester.pump(const Duration(seconds: 3));
      service.files.add('src/another-main.dart');
      service.scheduleQuickOpenRefresh(
        workspacePath: path,
        debounce: Duration.zero,
        allowIncremental: true,
      );
      await tester.pump(const Duration(milliseconds: 1));
      await tester.pump();
      expect(service.incrementalPreviousIds, ['index-1', 'index-2']);
      expect(await search(), hasLength(3));
      // Simulate a missed watcher notification: the scheduled full scan
      // must discover it even when no subsequent event arrives.
      service.files.add('other/missed-main.dart');
      await tester.pump(const Duration(milliseconds: 2100));
      await tester.pump();
      expect(service.startedSessionIds, [
        'index-1',
        'index-2',
        'index-3',
        'index-4',
      ]);
      expect(service.incrementalPreviousIds, hasLength(2));
      expect(await search(), hasLength(4));
      await tester.pump(const Duration(seconds: 6));
      expect(service.startedSessionIds, hasLength(4));
    },
  );

  testWidgets('queued full refresh cannot be replaced by watcher delta', (
    tester,
  ) async {
    final service = _RefreshingQuickOpenFileService()
      ..files.add('src/main.dart');
    addTearDown(service.dispose);
    const path = '/repo';
    await service.searchQuickOpenCached(
      workspacePath: path,
      excludedDirectories: const [],
      query: 'main',
      includeGitignored: false,
    );
    service.scheduleQuickOpenRefresh(
      workspacePath: path,
      debounce: Duration.zero,
    );
    service.scheduleQuickOpenRefresh(
      workspacePath: path,
      debounce: const Duration(seconds: 3),
      allowIncremental: true,
    );
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();
    expect(service.startedSessionIds, ['index-1', 'index-2']);
    expect(service.incrementalPreviousIds, isEmpty);
  });

  testWidgets(
    'file-only and directory-enabled searches keep independent caches',
    (tester) async {
      final service = _RefreshingQuickOpenFileService()
        ..files.add('src/deep/file.toml')
        ..directories.add('src/deep/empty-folder');
      addTearDown(service.dispose);
      const path = '/repo/alera';
      final filesOnly = await service.searchQuickOpenCached(
        workspacePath: path,
        excludedDirectories: const [],
        query: 'deep',
        includeGitignored: false,
      );
      final all = await service.searchQuickOpenCached(
        workspacePath: path,
        excludedDirectories: const [],
        query: 'deep',
        includeGitignored: false,
        includeDirectories: true,
      );
      expect(filesOnly.map((item) => item.relativePath), [
        'src/deep/file.toml',
      ]);
      expect(all.map((item) => item.relativePath), [
        'src/deep/file.toml',
        'src/deep/empty-folder',
      ]);
      expect(all.last.isDirectory, isTrue);
      expect(service.startedSessionIds, hasLength(1));
      expect(service.includeDirectoriesRequests, [false, true]);

      service.directories.add('src/deep/another-folder');
      service.scheduleQuickOpenRefresh(
        workspacePath: path,
        debounce: Duration.zero,
      );
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump();
      final cachedFiles = service.peekQuickOpenMatches(
        workspacePath: path,
        excludedDirectories: const [],
        query: 'deep',
        includeGitignored: false,
      );
      final cachedExplorer = service.peekQuickOpenMatches(
        workspacePath: path,
        excludedDirectories: const [],
        query: 'deep',
        includeGitignored: false,
        includeDirectories: true,
      );
      expect(cachedFiles, hasLength(1));
      expect(cachedExplorer, hasLength(3));
      expect(service.startedSessionIds, hasLength(2));
    },
  );

  testWidgets(
    'quick open bounds query history and replays only current modes',
    (tester) async {
      final service = _RefreshingQuickOpenFileService()
        ..files.add('query-39.txt');
      addTearDown(service.dispose);
      Future<List<native.WorkspaceQuickOpenMatch>> search(
        String query, {
        bool directories = false,
        bool ignored = false,
      }) => service.searchQuickOpenCached(
        workspacePath: '/repo',
        excludedDirectories: const [],
        query: query,
        includeGitignored: ignored,
        includeDirectories: directories,
      );
      for (var i = 0; i < 40; i++) {
        await search('query-$i');
      }
      // Cache is bounded even for empty result sets.
      expect(
        service.peekQuickOpenMatches(
          workspacePath: '/repo',
          excludedDirectories: const [],
          query: 'query-0',
          includeGitignored: false,
        ),
        isNull,
      );
      expect(
        service.peekQuickOpenMatches(
          workspacePath: '/repo',
          excludedDirectories: const [],
          query: 'query-16',
          includeGitignored: false,
        ),
        isNotNull,
      );
      final calls = service.includeDirectoriesRequests.length;
      await search('query-39');
      expect(
        service.includeDirectoriesRequests.length,
        calls,
        reason: 'warm same-generation query',
      );
      await search('folder', directories: true);
      await search('ignored', ignored: true);
      await search('ignored-folder', directories: true, ignored: true);
      final before = service.includeDirectoriesRequests.length;
      service.files.add('query-39-new.txt');
      service.scheduleQuickOpenRefresh(
        workspacePath: '/repo',
        debounce: Duration.zero,
      );
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump();
      expect(service.startedSessionIds, ['index-1', 'index-2']);
      expect(service.includeDirectoriesRequests.length - before, 4);
      expect((await search('query-39')).length, 2);
      expect(
        service.includeDirectoriesRequests.length - before,
        4,
        reason: 'refresh results are reused',
      );
      expect(
        service.peekQuickOpenMatches(
          workspacePath: '/repo',
          excludedDirectories: const [],
          query: 'query-38',
          includeGitignored: false,
        ),
        isNull,
      );
    },
  );

  test('identical concurrent queries share a single native search', () async {
    final service = _RefreshingQuickOpenFileService()..files.add('main.dart');
    addTearDown(service.dispose);
    Future<List<native.WorkspaceQuickOpenMatch>> search() =>
        service.searchQuickOpenCached(
          workspacePath: '/repo',
          excludedDirectories: const [],
          query: 'main',
          includeGitignored: false,
        );
    final first = search();
    final second = search();
    expect(identical(first, second), isTrue);
    final results = await Future.wait([first, second, search()]);
    expect(service.startedSessionIds, ['index-1']);
    expect(service.includeDirectoriesRequests, [false]);
    expect(results.every((r) => identical(r, results.first)), isTrue);
  });

  testWidgets('late query returns new-generation results after refresh', (
    tester,
  ) async {
    final service = _DelayedSearchQuickOpenFileService()
      ..files.add('old-main.dart');
    addTearDown(service.dispose);
    Future<List<native.WorkspaceQuickOpenMatch>> search() =>
        service.searchQuickOpenCached(
          workspacePath: '/repo',
          excludedDirectories: const [],
          query: 'main',
          includeGitignored: false,
        );
    final old = search();
    await service.firstSearchStarted.future;
    service.files
      ..clear()
      ..add('new-main.dart');
    service.scheduleQuickOpenRefresh(
      workspacePath: '/repo',
      debounce: Duration.zero,
    );
    await tester.pump(const Duration(milliseconds: 400));
    await tester.pump();
    expect(service.startedSessionIds, ['index-1', 'index-2']);
    final current = await search();
    expect(current.single.relativePath, 'new-main.dart');
    service.releaseFirst.complete();
    expect((await old).single.relativePath, 'new-main.dart');
    expect(
      service.includeDirectoriesRequests.length,
      2,
      reason: 'old completion reuses new generation rather than issuing redundant native search',
    );
  });

  test(
    'disposal retires a native session that finishes starting late',
    () async {
      final service = _DelayedQuickOpenFileService();
      final search = service.searchQuickOpenCached(
        workspacePath: '/repo',
        excludedDirectories: const [],
        query: 'main',
        includeGitignored: false,
      );
      final rejected = expectLater(search, throwsStateError);
      await service.dispose();
      service.started.complete(
        const native.WorkspaceQuickOpenSession(id: 'late', indexedFileCount: 0),
      );
      await rejected;
      expect(service.stopped, ['late']);
    },
  );

  group('WorkspaceFileService.applyGitStatusSnapshot', () {
    final service = WorkspaceFileService();

    test('returns the original empty entry list', () {
      final entries = <native.WorkspaceFileEntry>[];

      final result = service.applyGitStatusSnapshot(
        entries,
        const GitExplorerStatusSnapshot.empty(),
      );

      expect(identical(result, entries), isTrue);
    });

    test('reuses the list when the snapshot does not change any status', () {
      final entry = _workspaceEntry('main.dart');
      final entries = <native.WorkspaceFileEntry>[entry];

      final result = service.applyGitStatusSnapshot(
        entries,
        const GitExplorerStatusSnapshot.empty(),
      );

      expect(identical(result, entries), isTrue);
      expect(identical(result.single, entry), isTrue);
    });

    test('empty Git status snapshot does not read any listing entry', () {
      final entries = _CountedListing([
        _workspaceEntry(
          'main.dart',
          gitStatus: native.WorkspaceFileGitStatus.modified,
        ),
      ]);
      final result = service.applyGitStatusSnapshot(
        entries,
        const GitExplorerStatusSnapshot.empty(),
      );
      expect(result, same(entries));
      expect(entries.reads, 0);
      expect(result.single.gitStatus, native.WorkspaceFileGitStatus.modified);
    });

    test('reuses entries whose git status is already applied', () {
      final entry = _workspaceEntry(
        'main.dart',
        gitStatus: native.WorkspaceFileGitStatus.modified,
      );
      final entries = <native.WorkspaceFileEntry>[entry];

      final result = service.applyGitStatusSnapshot(
        entries,
        GitExplorerStatusSnapshot(<String, GitExplorerStatus>{
          'main.dart': GitExplorerStatus.modified,
        }),
      );

      expect(identical(result, entries), isTrue);
      expect(identical(result.single, entry), isTrue);
    });

    test('copies only changed entries and preserves entry metadata', () {
      final changed = _workspaceEntry(
        'src/main.dart',
        isIgnored: true,
        isHidden: true,
        isSymlink: true,
        isProtected: true,
        hasChildrenHint: true,
      );
      final untouched = _workspaceEntry(
        'README.md',
        gitStatus: native.WorkspaceFileGitStatus.added,
      );
      final entries = <native.WorkspaceFileEntry>[changed, untouched];

      final result = service.applyGitStatusSnapshot(
        entries,
        GitExplorerStatusSnapshot(<String, GitExplorerStatus>{
          'src/main.dart': GitExplorerStatus.untracked,
        }),
      );

      expect(identical(result, entries), isFalse);
      expect(identical(result[0], changed), isFalse);
      expect(identical(result[1], untouched), isTrue);
      expect(result[0].relativePath, changed.relativePath);
      expect(result[0].name, changed.name);
      expect(result[0].kind, changed.kind);
      expect(result[0].size, changed.size);
      expect(result[0].modifiedMillis, changed.modifiedMillis);
      expect(result[0].contentToken, changed.contentToken);
      expect(result[0].isIgnored, changed.isIgnored);
      expect(result[0].isHidden, changed.isHidden);
      expect(result[0].isSymlink, changed.isSymlink);
      expect(result[0].isProtected, changed.isProtected);
      expect(result[0].hasChildrenHint, changed.hasChildrenHint);
      expect(result[0].gitStatus, native.WorkspaceFileGitStatus.untracked);
      expect(result[1].gitStatus, native.WorkspaceFileGitStatus.added);
    });
  });

  group('WorkspaceFileService.prepareExplorerDirectoryRefresh', () {
    final service = WorkspaceFileService();

    List<native.WorkspaceFileEntry>? reference(
      List<native.WorkspaceFileEntry> raw,
      GitExplorerStatusSnapshot snapshot,
      List<native.WorkspaceFileEntry>? previous,
    ) {
      final overlaid = service.applyGitStatusSnapshot(raw, snapshot);
      return workspaceFileDirectoryChildrenUnchanged(previous, overlaid)
          ? null
          : overlaid;
    }

    test('same-length listing parity and immutable overlay prefix reuse', () {
      final raw = [
        _workspaceEntry('a/dirty'),
        _workspaceEntry('a/clean'),
        _workspaceEntry('a/dirty-2'),
        _workspaceEntry(
          'a/last',
          gitStatus: native.WorkspaceFileGitStatus.added,
        ),
      ];
      final snapshot = GitExplorerStatusSnapshot({
        'a/dirty': GitExplorerStatus.modified,
        'a/dirty-2': GitExplorerStatus.untracked,
        'missing/file': GitExplorerStatus.added,
      });
      final previous = service.applyGitStatusSnapshot(raw, snapshot);
      expect(
        service.prepareExplorerDirectoryRefresh(raw, snapshot, previous),
        isNull,
      );
      final fresh = [
        _workspaceEntry('a/dirty'),
        _workspaceEntry('a/clean'),
        _workspaceEntry('a/dirty-2'),
        _workspaceEntry(
          'a/renamed',
          gitStatus: native.WorkspaceFileGitStatus.added,
        ),
      ];
      final changed = service.prepareExplorerDirectoryRefresh(
        fresh,
        snapshot,
        previous,
      )!;
      expect(changed, reference(fresh, snapshot, previous));
      expect(changed[0], same(previous[0]));
      expect(changed[1], same(fresh[1]));
      expect(changed[2], same(previous[2]));
      expect(changed[3], same(fresh[3]));
      expect(previous.last.relativePath, 'a/last');
      expect(fresh.first.gitStatus, isNull);
      expect(previous.first.gitStatus, native.WorkspaceFileGitStatus.modified);

      for (final status in GitExplorerStatus.values) {
        for (final next in [
          const GitExplorerStatusSnapshot.empty(),
          GitExplorerStatusSnapshot({'a/dirty': status}),
          GitExplorerStatusSnapshot({'a/dirty-2': status, 'a/last': status}),
          GitExplorerStatusSnapshot({'unknown': status}),
        ]) {
          for (final rows in [
            raw,
            fresh,
            raw.reversed.toList(),
            raw.take(3).toList(),
            [...raw, raw.first],
            <native.WorkspaceFileEntry>[],
          ]) {
            for (final old in [
              null,
              previous,
              raw,
              <native.WorkspaceFileEntry>[],
            ]) {
              expect(
                service.prepareExplorerDirectoryRefresh(rows, next, old),
                reference(rows, next, old),
              );
            }
          }
        }
      }
    });

    test(
      'fused comparison checks every native field and effective Git badge',
      () {
        final raw = _workspaceEntry('src/file');
        final snapshot = GitExplorerStatusSnapshot({
          'src/file': GitExplorerStatus.added,
        });
        final old = service.applyGitStatusSnapshot([raw], snapshot);
        native.WorkspaceFileEntry variant(int field) =>
            native.WorkspaceFileEntry(
              relativePath: field == 0 ? 'src/other' : raw.relativePath,
              name: field == 1 ? 'other' : raw.name,
              kind: field == 2 ? native.WorkspaceFileKind.directory : raw.kind,
              size: field == 3 ? BigInt.from(99) : raw.size,
              modifiedMillis: field == 4 ? 99 : raw.modifiedMillis,
              contentToken: field == 5 ? 'new token' : raw.contentToken,
              isIgnored: field == 6,
              isHidden: field == 7,
              isSymlink: field == 8,
              isProtected: field == 9,
              hasChildrenHint: field == 10,
              gitStatus: field == 11
                  ? native.WorkspaceFileGitStatus.modified
                  : null,
            );
        for (var field = 0; field < 12; field++) {
          final rows = [variant(field)];
          final actual = service.prepareExplorerDirectoryRefresh(
            rows,
            snapshot,
            old,
          );
          expect(
            actual,
            reference(rows, snapshot, old),
            reason: 'field=$field',
          );
          if (field < 11) {
            expect(actual, isNotNull, reason: 'field=$field');
          } else {
            // The authoritative snapshot overrides a conflicting native badge.
            expect(actual, isNull);
          }
        }
      },
    );

    test(
      'sparse overlay reuses only matching badged rows across late changes',
      () {
        const count = 4096;
        List<native.WorkspaceFileEntry> listing() => [
          for (var i = 0; i < count; i++)
            _workspaceEntry(
              'src/file-$i',
              gitStatus: i % 37 == 0
                  ? native.WorkspaceFileGitStatus.added
                  : null,
            ),
        ];
        final raw = listing();
        final previousRaw = listing();
        final snapshot = GitExplorerStatusSnapshot({
          for (var i = 0; i < count; i += 103)
            raw[i].relativePath: GitExplorerStatus.values[i % 3],
          'unrelated/file': GitExplorerStatus.modified,
        });
        final previous = service.applyGitStatusSnapshot(previousRaw, snapshot);
        expect(
          service.prepareExplorerDirectoryRefresh(raw, snapshot, previous),
          isNull,
        );
        for (final index in [0, 1, 102, 103, 2048, count - 2, count - 1]) {
          final fresh = List<native.WorkspaceFileEntry>.of(raw);
          fresh[index] = _workspaceEntry('src/renamed-$index');
          final actual = service.prepareExplorerDirectoryRefresh(
            fresh,
            snapshot,
            previous,
          )!;
          expect(
            actual,
            reference(fresh, snapshot, previous),
            reason: 'index=$index',
          );
          if (index > 0 && index < count - 1) {
            for (var i = 0; i < index; i++) {
              final old = previous[i];
              final current = fresh[i];
              expect(
                actual[i],
                same(old.gitStatus != current.gitStatus ? old : current),
              );
            }
          }
        }
        for (final next in [
          const GitExplorerStatusSnapshot.empty(),
          GitExplorerStatusSnapshot({'src/file-9': GitExplorerStatus.added}),
          GitExplorerStatusSnapshot({
            'src/file-103': GitExplorerStatus.modified,
          }),
          GitExplorerStatusSnapshot({
            'unrelated/file': GitExplorerStatus.untracked,
          }),
        ]) {
          expect(
            service.prepareExplorerDirectoryRefresh(raw, next, previous),
            reference(raw, next, previous),
          );
        }
        final duplicates = [
          for (var i = 0; i < count; i++) _workspaceEntry('src/duplicate'),
        ];
        final repeated = GitExplorerStatusSnapshot({
          'src/duplicate': GitExplorerStatus.modified,
          'unrelated/path': GitExplorerStatus.added,
        });
        final oldDuplicates = service.applyGitStatusSnapshot(
          duplicates,
          repeated,
        );
        expect(
          service.prepareExplorerDirectoryRefresh(
            duplicates,
            repeated,
            oldDuplicates,
          ),
          isNull,
        );
        final changedDuplicates = List<native.WorkspaceFileEntry>.of(duplicates)
          ..[count - 2] = _workspaceEntry('src/other');
        expect(
          service.prepareExplorerDirectoryRefresh(
            changedDuplicates,
            repeated,
            oldDuplicates,
          ),
          reference(changedDuplicates, repeated, oldDuplicates),
        );
        expect(raw.first.gitStatus, native.WorkspaceFileGitStatus.added);
      },
    );
    test('sparse interior refresh does not rescan the clean prefix', () {
      const count = 40000;
      const changedAt = count - 137;
      final raw = [
        for (var i = 0; i < count; i++) _workspaceEntry('src/file-$i'),
      ];
      final snapshot = GitExplorerStatusSnapshot({
        for (var i = 0; i < count; i += 100)
          raw[i].relativePath: GitExplorerStatus.modified,
      });
      final previous = service.applyGitStatusSnapshot(raw, snapshot);
      final fresh = List<native.WorkspaceFileEntry>.of(raw)
        ..[changedAt] = _workspaceEntry('src/renamed');
      final countedRaw = _CountedListing(fresh);
      final countedOld = _CountedListing(previous);
      final result = service.prepareExplorerDirectoryRefresh(
        countedRaw,
        snapshot,
        countedOld,
      );
      expect(result, reference(fresh, snapshot, previous));
      expect(countedRaw.reads, lessThanOrEqualTo(count * 2 + 4));
      expect(countedOld.reads, lessThanOrEqualTo(changedAt + 403));
      expect(result![0], same(previous[0]));
      expect(result[1], same(fresh[1]));
      expect(result[changedAt], same(fresh[changedAt]));
    });
    test(
      'benchmark fused Git overlay and directory no-op comparison',
      () {
        const count = 40000;
        for (final (label, stride, changedAt) in [
          ('dense-noop', 1, -1),
          ('sparse-noop', 100, -1),
          ('dense-late-change', 1, count - 1),
          ('dense-early-change', 1, 0),
          ('dense-interior-change', 1, count - 137),
          ('sparse-interior-change', 100, count - 137),
          ('unrelated-noop', 0, -1),
          ('clean-noop', -1, -1),
        ]) {
          final raw = [
            for (var i = 0; i < count; i++) _workspaceEntry('src/file-$i'),
          ];
          final previousRaw = [
            for (var i = 0; i < count; i++) _workspaceEntry('src/file-$i'),
          ];
          final snapshot = GitExplorerStatusSnapshot({
            if (stride > 0)
              for (var i = 0; i < count; i += stride)
                raw[i].relativePath: GitExplorerStatus.values[i % 3],
            if (stride == 0) 'elsewhere/file': GitExplorerStatus.modified,
          });
          final previous = service.applyGitStatusSnapshot(
            previousRaw,
            snapshot,
          );
          if (changedAt >= 0) {
            raw[changedAt] = _workspaceEntry('src/renamed-$changedAt');
          }
          final expected = reference(raw, snapshot, previous);
          int measure(bool compact) {
            final watch = Stopwatch()..start();
            final result = compact
                ? service.prepareExplorerDirectoryRefresh(
                    raw,
                    snapshot,
                    previous,
                  )
                : reference(raw, snapshot, previous);
            watch.stop();
            expect(result, expected);
            return watch.elapsedMicroseconds;
          }

          measure(false);
          measure(true);
          final before = <int>[];
          final after = <int>[];
          for (var i = 0; i < 9; i++) {
            for (final compact in i.isEven ? [false, true] : [true, false]) {
              (compact ? after : before).add(measure(compact));
            }
          }
          before.sort();
          after.sort();
          // ignore: avoid_print
          print(
            'Git overlay $label rows=$count old_us=${before[4]} '
            'new_us=${after[4]} speedup=${before[4] / after[4]}',
          );
        }
      },
      skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
      timeout: const Timeout(Duration(minutes: 10)),
    );
  });
  group('EditorSessionRegistry', () {
    test(
      'forwards language navigation only to the live editor session',
      () async {
        final registry = EditorSessionRegistry();
        final commands = <EditorSessionNavigationCommand>[];
        final handle = EditorSessionHandle(
          isDirty: () => false,
          save: () async {},
          discard: () async {},
          runNavigationCommand: (command) async => commands.add(command),
        );

        registry.register('tab-1', handle);
        await registry.runNavigationCommand(
          'tab-1',
          EditorSessionNavigationCommand.goToDefinition,
        );
        await registry.runNavigationCommand(
          'tab-1',
          EditorSessionNavigationCommand.findReferences,
        );
        expect(commands, <EditorSessionNavigationCommand>[
          EditorSessionNavigationCommand.goToDefinition,
          EditorSessionNavigationCommand.findReferences,
        ]);

        registry.unregister('tab-1', handle);
        await registry.runNavigationCommand(
          'tab-1',
          EditorSessionNavigationCommand.goToDefinition,
        );
        expect(commands, hasLength(2));
      },
    );

    test(
      'keeps dirty document state after the editor widget unregisters',
      () async {
        final registry = EditorSessionRegistry();
        final document = registry.documentFor('tab-1')
          ..acceptLoaded(
            _editorFile(rawContent: 'original', displayContent: 'original'),
          )
          ..updateCurrentText('changed');
        var saveCount = 0;
        final handle = EditorSessionHandle(
          isDirty: () => document.isDirty,
          save: () async {
            saveCount += 1;
          },
          discard: () async {},
        );

        registry.register('tab-1', handle);
        expect(registry.isDirty('tab-1'), isTrue);
        await registry.save('tab-1');
        expect(saveCount, 1);

        registry.unregister('tab-1', handle);
        expect(registry.isDirty('tab-1'), isTrue);
        await registry.save('tab-1');
        expect(saveCount, 1);

        registry.forget('tab-1');
        expect(registry.isDirty('tab-1'), isFalse);
      },
    );

    test('releases a path notifier once nothing references its path', () {
      final registry = EditorSessionRegistry();
      registry
          .documentFor('tab-1')
          .attachFile(
            workspacePath: '/repo/alera',
            relativePath: 'docs/readme.md',
          );
      final notifier = registry.documentChangesForPath(
        workspacePath: '/repo/alera',
        relativePath: 'docs/readme.md',
      );

      registry.forget('tab-1');

      // A rebuilt viewer obtains a fresh notifier: the old one was dropped
      // instead of accumulating one entry per file ever opened.
      final next = registry.documentChangesForPath(
        workspacePath: '/repo/alera',
        relativePath: 'docs/readme.md',
      );
      expect(identical(next, notifier), isFalse);
    });

    test('keeps a path notifier alive while a viewer is listening', () {
      final registry = EditorSessionRegistry();
      registry
          .documentFor('tab-1')
          .attachFile(
            workspacePath: '/repo/alera',
            relativePath: 'docs/readme.md',
          );
      final notifier = registry.documentChangesForPath(
        workspacePath: '/repo/alera',
        relativePath: 'docs/readme.md',
      );
      void listener() {}
      notifier.addListener(listener);

      registry.forget('tab-1');

      final next = registry.documentChangesForPath(
        workspacePath: '/repo/alera',
        relativePath: 'docs/readme.md',
      );
      expect(identical(next, notifier), isTrue);
      notifier.removeListener(listener);
    });

    test('load errors clear dirty and saveable document state', () {
      final registry = EditorSessionRegistry();
      final document = registry.documentFor('tab-1')
        ..acceptLoaded(
          _editorFile(rawContent: 'original', displayContent: 'original'),
        )
        ..updateCurrentText('changed');

      expect(document.isDirty, isTrue);
      expect(document.canSave, isTrue);

      document.acceptLoadError(StateError('failed to load'));

      expect(document.isDirty, isFalse);
      expect(document.canSave, isFalse);
      expect(document.loadedText, isNull);
      expect(document.currentText, isNull);
      expect(document.contentToken, isNull);
      expect(document.loadError, isA<StateError>());
    });

    test('returns dirty editor text for a matching document path', () {
      final registry = EditorSessionRegistry();
      registry.documentFor('tab-1')
        ..attachFile(
          workspacePath: '/repo/alera',
          relativePath: 'docs/readme.md',
        )
        ..acceptLoaded(
          _editorFile(rawContent: '# Saved', displayContent: '# Saved'),
        )
        ..updateCurrentText('# Dirty');

      expect(
        registry.dirtyTextForPath(
          workspacePath: '/repo/alera',
          relativePath: 'docs/readme.md',
        ),
        '# Dirty',
      );
      expect(
        registry.dirtyTextForPath(
          workspacePath: '/repo/alera',
          relativePath: 'docs/other.md',
        ),
        isNull,
      );
    });

    test('does not return clean editor text for a matching document path', () {
      final registry = EditorSessionRegistry();
      registry.documentFor('tab-1')
        ..attachFile(
          workspacePath: '/repo/alera',
          relativePath: 'docs/readme.md',
        )
        ..acceptLoaded(
          _editorFile(rawContent: '# Saved', displayContent: '# Saved'),
        );

      expect(
        registry.dirtyTextForPath(
          workspacePath: '/repo/alera',
          relativePath: 'docs/readme.md',
        ),
        isNull,
      );
    });

    test('does not return dirty text from a document with load errors', () {
      final registry = EditorSessionRegistry();
      registry.documentFor('tab-1')
        ..attachFile(
          workspacePath: '/repo/alera',
          relativePath: 'docs/readme.md',
        )
        ..acceptLoaded(
          _editorFile(rawContent: '# Saved', displayContent: '# Saved'),
        )
        ..updateCurrentText('# Dirty')
        ..acceptLoadError(StateError('failed to load'));

      expect(
        registry.dirtyTextForPath(
          workspacePath: '/repo/alera',
          relativePath: 'docs/readme.md',
        ),
        isNull,
      );
    });

    test('reports whether document text actually changed', () {
      final registry = EditorSessionRegistry();
      var notifications = 0;
      registry.addListener(() => notifications += 1);
      final document = registry.documentFor('tab-1')
        ..acceptLoaded(
          _editorFile(rawContent: 'original', displayContent: 'original'),
        );
      notifications = 0;

      expect(document.updateCurrentText('original'), isFalse);
      expect(notifications, 0);
      expect(document.updateCurrentText('changed'), isTrue);
      expect(notifications, 1);
    });

    test(
      'notifies listeners when document content changes and is forgotten',
      () {
        final registry = EditorSessionRegistry();
        var notifications = 0;
        registry.addListener(() {
          notifications += 1;
        });

        registry.documentFor('tab-1')
          ..attachFile(
            workspacePath: '/repo/alera',
            relativePath: 'docs/readme.md',
          )
          ..acceptLoaded(
            _editorFile(rawContent: '# Saved', displayContent: '# Saved'),
          )
          ..updateCurrentText('# Dirty');
        registry.forget('tab-1');

        expect(notifications, 4);
      },
    );

    test('notifies only listeners for the changed document path', () {
      final registry = EditorSessionRegistry();
      var readmeNotifications = 0;
      var otherNotifications = 0;
      registry
          .documentChangesForPath(
            workspacePath: '/repo/alera',
            relativePath: 'docs/readme.md',
          )
          .addListener(() => readmeNotifications += 1);
      registry
          .documentChangesForPath(
            workspacePath: '/repo/alera',
            relativePath: 'docs/other.md',
          )
          .addListener(() => otherNotifications += 1);

      registry.documentFor('tab-1')
        ..attachFile(
          workspacePath: '/repo/alera',
          relativePath: 'docs/readme.md',
        )
        ..acceptLoaded(
          _editorFile(rawContent: '# Saved', displayContent: '# Saved'),
        )
        ..updateCurrentText('# Dirty');

      expect(readmeNotifications, 3);
      expect(otherNotifications, 0);
    });

    test(
      'saveAll writes dirty documents without live editor widgets',
      () async {
        final registry = EditorSessionRegistry();
        final service = _FakeWorkspaceFileService();
        registry.documentFor('tab-1')
          ..attachFile(workspacePath: '/repo/alera', relativePath: 'note.txt')
          ..acceptLoaded(
            _editorFile(rawContent: 'original', displayContent: 'original'),
          )
          ..updateCurrentText('changed');

        final savedCount = await registry.saveAll(service);

        expect(savedCount, 1);
        expect(service.writes.single.relativePath, 'note.txt');
        expect(service.writes.single.currentDisplayContent, 'changed');
        expect(service.writes.single.originalRawContent, 'original');
        expect(service.writes.single.originalDisplayContent, 'original');
        expect(registry.isDirty('tab-1'), isFalse);
      },
    );

    test('saveAll preserves raw tabs on unchanged lines', () async {
      final registry = EditorSessionRegistry();
      final service = _FakeWorkspaceFileService();
      registry.documentFor('tab-1')
        ..attachFile(workspacePath: '/repo/alera', relativePath: 'note.txt')
        ..acceptLoaded(
          _editorFile(
            rawContent: '\talpha\n\tbeta\n\tgamma\n',
            displayContent: '    alpha\n    beta\n    gamma\n',
          ),
          tabSize: 4,
        )
        ..updateCurrentText('    alpha\n    beta changed\n    gamma\n');

      final savedCount = await registry.saveAll(service);

      expect(savedCount, 1);
      expect(service.writes.single.relativePath, 'note.txt');
      expect(
        service.writes.single.currentDisplayContent,
        '    alpha\n'
        '    beta changed\n'
        '    gamma\n',
      );
      expect(
        service.writes.single.originalRawContent,
        '\talpha\n'
        '\tbeta\n'
        '\tgamma\n',
      );
      expect(
        service.writes.single.originalDisplayContent,
        '    alpha\n'
        '    beta\n'
        '    gamma\n',
      );
      expect(service.writes.single.tabSize, 4);
      expect(service.writes.single.encoding, native.WorkspaceTextEncoding.utf8);
      expect(registry.isDirty('tab-1'), isFalse);
    });

    test('updates cached document paths after a folder move', () {
      final registry = EditorSessionRegistry();
      final document = registry.documentFor('tab-1')
        ..attachFile(
          workspacePath: '/repo/alera',
          relativePath: 'src/main.dart',
        );

      registry.updateDocumentPathsAfterMove(
        workspacePath: '/repo/alera',
        oldRelativePath: 'src',
        newRelativePath: 'lib/src',
      );

      expect(document.relativePath, 'lib/src/main.dart');
    });

    test('keeps reveal pending when live session has no reveal callback', () {
      final registry = EditorSessionRegistry();
      const target = WorkspaceEditorRevealTarget(
        line: 3,
        column: 5,
        matchLength: 2,
      );
      registry.register(
        'tab-1',
        EditorSessionHandle(
          isDirty: () => false,
          save: () async {},
          discard: () async {},
        ),
      );

      registry.reveal('tab-1', target);

      expect(registry.takePendingReveal('tab-1'), target);
    });

    test(
      'external watcher reloads only clean documents with a changed disk token',
      () async {
        final registry = EditorSessionRegistry();
        addTearDown(registry.dispose);
        final service = _FakeWorkspaceFileService()
          ..contentTokens['note.txt'] = 'token-1';
        final document = registry.documentFor('tab-1')
          ..attachFile(workspacePath: '/repo/alera', relativePath: 'note.txt')
          ..acceptLoaded(
            _editorFile(
              rawContent: 'original',
              displayContent: 'original',
              contentToken: 'token-1',
            ),
          );
        var reloads = 0;
        registry.register(
          'tab-1',
          EditorSessionHandle(
            isDirty: () => document.isDirty,
            save: () async {},
            discard: () async {},
            reload: () async => reloads += 1,
          ),
        );

        await registry.reloadExternallyChangedCleanFiles(
          workspaceFiles: service,
          workspacePath: '/repo/alera',
          relativePaths: const <String>['note.txt'],
        );
        expect(reloads, 0, reason: 'Alera own-save events must be ignored');

        service.contentTokens['note.txt'] = 'token-2';
        await registry.reloadExternallyChangedCleanFiles(
          workspaceFiles: service,
          workspacePath: '/repo/alera',
          relativePaths: const <String>['note.txt'],
        );
        expect(reloads, 1);

        document.updateCurrentText('local edit');
        service.contentTokens['note.txt'] = 'token-3';
        final readsBeforeDirtyEvent = service.contentTokenReads.length;
        await registry.reloadExternallyChangedCleanFiles(
          workspaceFiles: service,
          workspacePath: '/repo/alera',
          relativePaths: const <String>['note.txt'],
        );
        expect(reloads, 1, reason: 'dirty editor content must not be replaced');
        expect(service.contentTokenReads, hasLength(readsBeforeDirtyEvent));
      },
    );

    test(
      'reload invokes the live editor callback only for clean documents',
      () async {
        final registry = EditorSessionRegistry();
        var dirty = false;
        var reloadCount = 0;
        final handle = EditorSessionHandle(
          isDirty: () => dirty,
          save: () async {},
          discard: () async {
            dirty = false;
          },
          reload: () async {
            reloadCount += 1;
          },
        );
        registry.register('tab-1', handle);

        registry.reload('tab-1');
        expect(reloadCount, 1);

        dirty = true;
        registry.reload('tab-1');
        expect(reloadCount, 1);
      },
    );

    test('clears clean snapshot when live session has no reload callback', () {
      final registry = EditorSessionRegistry();
      final document = registry.documentFor('tab-1')
        ..attachFile(workspacePath: '/repo/alera', relativePath: 'note.txt')
        ..acceptLoaded(
          _editorFile(rawContent: 'original', displayContent: 'original'),
        );
      registry.register(
        'tab-1',
        EditorSessionHandle(
          isDirty: () => false,
          save: () async {},
          discard: () async {},
        ),
      );

      registry.reloadCleanFiles(
        workspacePath: '/repo/alera',
        relativePaths: const <String>['note.txt'],
      );

      expect(document.hasSnapshot, isFalse);
    });
  });
}

class _FakeWorkspaceFileService extends WorkspaceFileService {
  final List<_EditorWrite> writes = <_EditorWrite>[];
  final Map<String, String?> contentTokens = <String, String?>{};
  final List<String> contentTokenReads = <String>[];

  @override
  Future<String?> contentTokenForFile({
    required String workspacePath,
    required String relativePath,
  }) async {
    contentTokenReads.add(relativePath);
    return contentTokens[relativePath];
  }

  @override
  Future<native.WorkspaceEditorTextFile> writeEditorTextFile({
    required String workspacePath,
    required String relativePath,
    required String currentDisplayContent,
    required String? originalRawContent,
    required String? originalDisplayContent,
    required String? expectedContentToken,
    required bool overwriteIfChanged,
    required int tabSize,
    required native.WorkspaceTextEncoding encoding,
  }) async {
    writes.add(
      _EditorWrite(
        relativePath: relativePath,
        currentDisplayContent: currentDisplayContent,
        originalRawContent: originalRawContent,
        originalDisplayContent: originalDisplayContent,
        tabSize: tabSize,
        encoding: encoding,
      ),
    );
    return native.WorkspaceEditorTextFile(
      rawContent: currentDisplayContent,
      displayContent: currentDisplayContent,
      contentToken: '$relativePath-saved',
      modifiedMillis: 1,
      size: .from(currentDisplayContent.length),
      encoding: encoding,
    );
  }
}

class _ExpiringQuickOpenFileService extends WorkspaceFileService {
  _ExpiringQuickOpenFileService({this.firstSearchError});

  final native.WorkspaceFileError? firstSearchError;
  final List<String> startedSessionIds = <String>[];
  final List<String> searchedSessionIds = <String>[];
  final List<bool> includeGitignoredRequests = <bool>[];

  @override
  Future<native.WorkspaceQuickOpenSession> startQuickOpenSession({
    required String workspacePath,
    required List<String> excludedDirectories,
  }) async {
    final id = 'session-${startedSessionIds.length + 1}';
    startedSessionIds.add(id);
    return native.WorkspaceQuickOpenSession(id: id, indexedFileCount: 1);
  }

  @override
  Future<List<native.WorkspaceQuickOpenMatch>> searchQuickOpenSession({
    required native.WorkspaceQuickOpenSession session,
    required String query,
    required bool includeGitignored,
    int limit = 50,
    bool includeDirectories = false,
  }) async {
    searchedSessionIds.add(session.id);
    includeGitignoredRequests.add(includeGitignored);
    if (session.id == 'session-1') {
      throw firstSearchError ??
          const native.WorkspaceFileError(
            kind: native.WorkspaceFileErrorKind.notFound,
            context: 'quick open session not found',
          );
    }
    return const <native.WorkspaceQuickOpenMatch>[
      native.WorkspaceQuickOpenMatch(
        relativePath: 'lib/main.dart',
        score: 1,
        isDirectory: false,
      ),
    ];
  }

  @override
  Future<void> stopQuickOpenSession({
    required native.WorkspaceQuickOpenSession session,
  }) async {}
}

class _RefreshingQuickOpenFileService extends WorkspaceFileService {
  final incrementalPreviousIds = <String>[];

  @override
  Future<native.WorkspaceQuickOpenRefresh> refreshQuickOpenSession({
    required String workspacePath,
    required List<String> excludedDirectories,
    required native.WorkspaceQuickOpenSession previous,
  }) async {
    incrementalPreviousIds.add(previous.id);
    return native.WorkspaceQuickOpenRefresh(
      session: await startQuickOpenSession(
        workspacePath: workspacePath,
        excludedDirectories: excludedDirectories,
      ),
      incremental: true,
    );
  }

  final List<String> files = <String>[];
  final List<String> directories = <String>[];
  final List<String> startedSessionIds = <String>[];
  final List<bool> includeDirectoriesRequests = <bool>[];
  final Map<String, List<String>> _indexedFiles = <String, List<String>>{};
  final Map<String, List<String>> _indexedDirectories =
      <String, List<String>>{};

  @override
  Future<native.WorkspaceQuickOpenSession> startQuickOpenSession({
    required String workspacePath,
    required List<String> excludedDirectories,
  }) async {
    final id = 'index-${startedSessionIds.length + 1}';
    startedSessionIds.add(id);
    _indexedFiles[id] = List<String>.of(files);
    _indexedDirectories[id] = List<String>.of(directories);
    return native.WorkspaceQuickOpenSession(
      id: id,
      indexedFileCount: files.length,
    );
  }

  @override
  Future<List<native.WorkspaceQuickOpenMatch>> searchQuickOpenSession({
    required native.WorkspaceQuickOpenSession session,
    required String query,
    required bool includeGitignored,
    int limit = 50,
    bool includeDirectories = false,
  }) async {
    includeDirectoriesRequests.add(includeDirectories);
    return <native.WorkspaceQuickOpenMatch>[
      for (final path in _indexedFiles[session.id] ?? const <String>[])
        if (path.contains(query))
          native.WorkspaceQuickOpenMatch(
            relativePath: path,
            score: 1,
            isDirectory: false,
          ),
      if (includeDirectories)
        for (final path in _indexedDirectories[session.id] ?? const <String>[])
          if (path.contains(query))
            native.WorkspaceQuickOpenMatch(
              relativePath: path,
              score: 1,
              isDirectory: true,
            ),
    ].take(limit).toList();
  }

  @override
  Future<void> stopQuickOpenSession({
    required native.WorkspaceQuickOpenSession session,
  }) async {}
}

class _DelayedSearchQuickOpenFileService
    extends _RefreshingQuickOpenFileService {
  final firstSearchStarted = Completer<void>();
  final releaseFirst = Completer<void>();

  @override
  Future<List<native.WorkspaceQuickOpenMatch>> searchQuickOpenSession({
    required native.WorkspaceQuickOpenSession session,
    required String query,
    required bool includeGitignored,
    int limit = 50,
    bool includeDirectories = false,
  }) async {
    final matches = await super.searchQuickOpenSession(
      session: session,
      query: query,
      includeGitignored: includeGitignored,
      limit: limit,
      includeDirectories: includeDirectories,
    );
    if (session.id == 'index-1' && !firstSearchStarted.isCompleted) {
      firstSearchStarted.complete();
      await releaseFirst.future;
    }
    return matches;
  }
}

class _DelayedQuickOpenFileService extends WorkspaceFileService {
  final started = Completer<native.WorkspaceQuickOpenSession>();
  final stopped = <String>[];

  @override
  Future<native.WorkspaceQuickOpenSession> startQuickOpenSession({
    required String workspacePath,
    required List<String> excludedDirectories,
  }) => started.future;

  @override
  Future<void> stopQuickOpenSession({
    required native.WorkspaceQuickOpenSession session,
  }) async {
    stopped.add(session.id);
  }
}

native.WorkspaceFileEntry _workspaceEntry(
  String relativePath, {
  native.WorkspaceFileGitStatus? gitStatus,
  bool isIgnored = false,
  bool isHidden = false,
  bool isSymlink = false,
  bool isProtected = false,
  bool hasChildrenHint = false,
}) {
  return native.WorkspaceFileEntry(
    relativePath: relativePath,
    name: relativePath.split('/').last,
    kind: native.WorkspaceFileKind.file,
    size: .from(42),
    modifiedMillis: 7,
    contentToken: '$relativePath-token',
    isIgnored: isIgnored,
    isHidden: isHidden,
    isSymlink: isSymlink,
    isProtected: isProtected,
    hasChildrenHint: hasChildrenHint,
    gitStatus: gitStatus,
  );
}

native.WorkspaceEditorTextFile _editorFile({
  required String rawContent,
  required String displayContent,
  String contentToken = 'token-1',
  native.WorkspaceTextEncoding encoding = native.WorkspaceTextEncoding.utf8,
}) {
  return native.WorkspaceEditorTextFile(
    rawContent: rawContent,
    displayContent: displayContent,
    contentToken: contentToken,
    modifiedMillis: 0,
    size: .from(rawContent.length),
    encoding: encoding,
  );
}

class const _EditorWrite({
  required final String relativePath,
  required final String currentDisplayContent,
  required final String? originalRawContent,
  required final String? originalDisplayContent,
  required final int tabSize,
  required final native.WorkspaceTextEncoding encoding,
});

final class _CountedListing extends ListBase<native.WorkspaceFileEntry> {
  _CountedListing(this._entries);
  final List<native.WorkspaceFileEntry> _entries;
  int reads = 0;

  @override
  int get length => _entries.length;

  @override
  set length(int value) => throw UnsupportedError('Immutable listing');

  @override
  native.WorkspaceFileEntry operator [](int index) {
    reads++;
    return _entries[index];
  }

  @override
  void operator []=(int index, native.WorkspaceFileEntry value) =>
      throw UnsupportedError('Immutable listing');
}
