import 'dart:async';
import 'dart:io';

import 'package:alera/src/features/workbench/application/mcp_unmounted_git.dart';
import 'package:alera/src/features/workbench/application/mcp_git_diff_snapshot.dart';
import 'package:alera/src/features/workbench/application/workbench_branch_favorites.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'fake_git_backend.dart';

class _PagedDiffBackend extends FakeGitBackend {
  _PagedDiffBackend(this.paths);
  final List<String> paths;
  final textByPath = <String, String>{};
  final incomplete = <String>{};
  final visited = <String>[];
  String? foreignPatch;
  void Function(String path)? onLoad;

  @override
  Future<List<String>?> diffChangedPaths(String path) async => paths.toList();

  GitDiffResult patch(String filePath) {
    visited.add(filePath);
    onLoad?.call(filePath);
    return GitDiffResult(
      files: [
        GitDiffFile(
          path: foreignPatch ?? filePath,
          area: .staged,
          status: .modified,
          lines: [
            GitDiffLine.addition(textByPath[filePath] ?? '+ordinary change'),
          ],
          linePreviewTruncated: incomplete.contains(filePath),
        ),
      ],
    );
  }

  @override
  Future<GitDiffResult> commitDiff({
    required String path,
    required String commitOid,
    String? parentOid,
    String? filePath,
    String? oldPath,
    GitDiffWhitespaceMode whitespaceMode = GitDiffWhitespaceMode.normal,
  }) async {
    calls.add(
      GitBackendCall('commitDiff', {
        'path': path,
        'commitOid': commitOid,
        'parentOid': parentOid,
        'filePath': filePath,
        'oldPath': oldPath,
        'whitespaceMode': whitespaceMode,
      }),
    );
    return patch(filePath!);
  }

  @override
  Future<GitDiffResult> diffAll({
    required String path,
    String? filePath,
    GitDiffWhitespaceMode whitespaceMode = GitDiffWhitespaceMode.normal,
  }) async => patch(filePath!);
}

class _PagedHistoryBackend extends FakeGitBackend {
  _PagedHistoryBackend(this.items);
  final List<GitHistoryItem> items;

  @override
  Future<GitHistoryResult> history(
    String path, {
    int? limit,
    String? baseRef,
    bool includeAllRefs = false,
    List<String>? includedRefs,
    int? offset,
    String? filePath,
  }) async {
    final start = offset ?? 0;
    final count = limit ?? 200;
    return GitHistoryResult(
      items: items.skip(start).take(count).toList(),
      hasIncomingChanges: false,
      hasOutgoingChanges: false,
      hasMore: start + count < items.length,
      limit: count,
    );
  }
}

void main() {
  late Directory root;
  late Workspace workspace;
  late FakeGitBackend backend;
  late bool live;
  final head = 'a' * 40;
  final base = 'b' * 40;
  const history = GitHistoryResult(
    items: [
      GitHistoryItem(
        id: 'sha',
        parentIds: ['parent'],
        subject: 'subject',
        message: 'subject\n\n正文😀 needle',
        references: [
          GitHistoryItemRef(id: 'refs/heads/main', name: 'main'),
          GitHistoryItemRef(id: 'refs/heads/merged', name: 'merged'),
        ],
      ),
    ],
    hasIncomingChanges: false,
    hasOutgoingChanges: false,
    hasMore: true,
    limit: 200,
  );
  const patch = GitDiffResult(
    files: [
      GitDiffFile(
        path: 'file.txt',
        area: .staged,
        status: .modified,
        lines: [GitDiffLine.addition('+needle')],
      ),
    ],
  );
  setUp(() async {
    root = await Directory.systemTemp.createTemp('alera-mcp-git-');
    final now = DateTime(2026);
    workspace = Workspace(
      id: 'w',
      projectId: 'p',
      name: 'fixture',
      path: root.path,
      createdAt: now,
      updatedAt: now,
      kind: .main,
      status: .active,
    );
    backend = FakeGitBackend()
      ..gitHistoryResult = history
      ..gitDiffResult = patch
      ..gitDiffAllResult = patch
      ..gitCommitDiffResult = patch
      ..fileRevisionDiffResult = patch;
    live = true;
  });
  tearDown(() async {
    await root.delete(recursive: true);
  });

  WorkspaceTabRecord tab(WorkspaceTabKind kind, Map<String, Object?> payload) =>
      WorkspaceTabRecord(
        id: 'tab',
        workspaceId: 'w',
        kind: kind,
        title: 'fixture',
        createdAt: DateTime(2026),
        updatedAt: DateTime(2026),
        payload: payload,
      );
  Future<String?> read(
    WorkspaceTabRecord tab, {
    WorkbenchViewPrefs prefs = WorkbenchViewPrefs.defaults,
  }) => readUnmountedGitSnapshot(
    workspace: workspace,
    tab: tab,
    backend: backend,
    prefs: prefs,
    isCurrent: () => live,
  );

  test('pinned diff reaches file 23 and keeps incomplete preview counts on final miss', () async {
    final paths = List.generate(
      27,
      (i) => 'src/file${i.toString().padLeft(2, '0')}.txt',
    );
    final paged = _PagedDiffBackend(paths)
      ..textByPath[paths[22]] = '+late 正文😀 needle'
      ..incomplete.add(paths[2]);
    paged.compareRangeResult = GitCommitCompareResult(
      summary: GitCommitCompareSummary(
        commitOid: head,
        parentOid: base,
        compareRef: head,
        baseRef: base,
        changedFiles: paths.length,
        status: .ready,
      ),
      entries: [
        for (final path in paths.reversed)
          GitCommitChangeEntry(
            path: path,
            status: .modified,
            oldPath: path == paths[22] ? 'old/renamed.txt' : null,
          ),
      ],
    );
    final record = tab(.gitDiff, {
      workspaceTabGitDiffSourcePayloadKey: 'branchCompare',
      workspaceTabGitDiffCommitOidPayloadKey: head,
      workspaceTabGitDiffParentOidPayloadKey: base,
    });
    Future<Map<String, Object?>?> search(
      String cursor, {
      String query = 'needle',
      String window = 'one',
    }) => searchUnmountedGitDiffBatch(
      workspace: workspace,
      tab: record,
      backend: paged,
      prefs: WorkbenchViewPrefs.defaults,
      isCurrent: () => live,
      windowId: window,
      query: query,
      cursor: cursor,
    );
    var cursor = 'start';
    var scanned = 0;
    Map<String, Object?>? hit;
    for (var batch = 0; batch < 5; batch++) {
      final result = (await search(cursor))!;
      expect(result['unitCount'], 27);
      scanned += result['scannedUnits'] as int;
      expect(result['incompleteUnits'], 1);
      if (result['found'] == true) {
        hit = result;
        break;
      }
      cursor = result['nextGitDiffCursor'] as String;
    }
    expect(scanned, 23);
    expect(hit?['filePath'], paths[22]);
    expect(hit?['unitNumber'], 23);
    expect(hit?['snippet'], contains('正文😀 needle'));
    expect(paged.visited, paths.take(23));
    expect(
      paged.calls.where((c) => c.method == 'commitDiff').last.args['oldPath'],
      'old/renamed.txt',
    );
    cursor = 'start';
    scanned = 0;
    for (var batch = 0; batch < 5; batch++) {
      final result = (await search(cursor, query: 'absent'))!;
      expect(result['found'], false);
      scanned += result['scannedUnits'] as int;
      expect(result['incompleteUnits'], 1);
      if (result['nextGitDiffCursor'] == null) break;
      cursor = result['nextGitDiffCursor'] as String;
    }
    expect(scanned, 27);
    final first = (await search('start'))!;
    final next = first['nextGitDiffCursor'] as String;
    expect(await search(next, window: 'other'), isNull);
    expect(await search(next, query: 'other'), isNull);
    paged.compareRangeResult = GitCommitCompareResult(
      summary: GitCommitCompareSummary(
        commitOid: head,
        parentOid: 'c' * 40,
        compareRef: head,
        baseRef: base,
        changedFiles: paths.length,
        status: .ready,
      ),
      entries: paged.compareRangeResult.entries,
    );
    expect(await search(next), isNull);
  });

  test('live worktree diff verifies inventory, leading and overlap patches; stale batch fails', () async {
    final paths = List.generate(
      19,
      (i) => 'file${i.toString().padLeft(2, '0')}.txt',
    );
    final paged = _PagedDiffBackend(paths)..textByPath[paths.last] = '+needle';
    final record = tab(.gitDiff, {workspaceTabGitDiffScopePayloadKey: 'all'});
    Future<Map<String, Object?>?> search(String cursor) =>
        searchUnmountedGitDiffBatch(
          workspace: workspace,
          tab: record,
          backend: paged,
          prefs: WorkbenchViewPrefs.defaults,
          isCurrent: () => live,
          windowId: 'one',
          query: 'needle',
          cursor: cursor,
        );
    final first = (await search('start'))!;
    final next = first['nextGitDiffCursor'] as String;
    expect(first['scannedUnits'], 8);
    paged.textByPath[paths.first] = '+changed first';
    expect(await search(next), isNull);
    paged.textByPath.remove(paths.first);
    paged.textByPath[paths[7]] = '+changed boundary';
    expect(await search(next), isNull);
    paged.textByPath.remove(paths[7]);
    paths.add('zzz.txt');
    expect(await search(next), isNull);
    paths.removeLast();
    final second = (await search(next))!;
    final third = second['nextGitDiffCursor'] as String;
    final hit = (await search(third))!;
    expect(hit['unitNumber'], 19);
    expect(hit['filePath'], paths.last);
    paged.foreignPatch = '../other.txt';
    expect(await search('start'), isNull);
    paged.foreignPatch = null;
    paged.onLoad = (_) {
      live = false;
    };
    expect(await search('start'), isNull);
  });

  test('history batch reaches commit 257, completes misses and rejects stale cursors', () async {
    final paged = _PagedHistoryBackend(
      List.generate(
        300,
        (i) => GitHistoryItem(
          id: (i + 1).toRadixString(16).padLeft(40, '0'),
          parentIds: const [],
          subject: 'commit $i',
          message: i == 256 ? 'body only 正文😀 needle' : 'ordinary commit $i',
        ),
      ),
    );
    final record = tab(.gitHistory, {});
    Future<Map<String, Object?>?> search(
      String cursor, {
      String query = 'needle',
      String window = 'one',
    }) => searchUnmountedGitHistoryBatch(
      workspace: workspace,
      tab: record,
      backend: paged,
      prefs: WorkbenchViewPrefs.defaults,
      isCurrent: () => live,
      windowId: window,
      query: query,
      cursor: cursor,
    );
    var cursor = 'start';
    var count = 0;
    Map<String, Object?>? hit;
    for (var i = 0; i < 16; i++) {
      final result = (await search(cursor))!;
      count += result['scannedUnits'] as int;
      if (result['found'] == true) {
        hit = result;
        break;
      }
      cursor = result['nextGitCursor'] as String;
    }
    expect(count, 257);
    expect(hit?['unitNumber'], 257);
    expect(hit?['snippet'], contains('正文😀 needle'));
    cursor = 'start';
    count = 0;
    for (var i = 0; i < 16; i++) {
      final result = (await search(cursor, query: 'not present'))!;
      expect(result['found'], false);
      count += result['scannedUnits'] as int;
      if (result['nextGitCursor'] == null) break;
      cursor = result['nextGitCursor'] as String;
    }
    expect(count, 300);
    final first = (await search('start'))!;
    final next = first['nextGitCursor'] as String;
    expect(await search(next, window: 'other'), isNull);
    expect(await search(next, query: 'other'), isNull);
    paged.items.insert(
      0,
      GitHistoryItem(
        id: 'a' * 40,
        parentIds: const [],
        subject: 'new',
        message: 'new',
      ),
    );
    expect(await search(next), isNull);
    paged.items.removeAt(0);
    final second = (await search(next))!;
    final third = second['nextGitCursor'] as String;
    paged.items[63] = GitHistoryItem(
      id: 'b' * 40,
      parentIds: const [],
      subject: 'changed boundary',
      message: 'changed',
    );
    expect(await search(third), isNull);
    live = false;
    expect(await search('start'), isNull);
  });

  test(
    'history preserves nested repository, file/ref scope and complete message',
    () async {
      final nested = await Directory(p.join(root.path, 'nested')).create();
      final record = tab(.gitHistory, {
        workspaceTabGitDiffRootPayloadKey: 'nested',
        workspaceTabGitHistoryFilePathPayloadKey: 'file.txt',
        workspaceTabGitHistoryAllBranchesPayloadKey: false,
        workspaceTabGitHistorySelectedRefPayloadKey: 'topic',
      });
      final text = await read(record);
      expect(text, contains('正文😀 needle'));
      expect(text, contains('More history may exist'));
      final call = backend.calls.singleWhere((c) => c.method == 'history');
      expect(call.args['path'], await nested.resolveSymbolicLinks());
      expect(call.args['baseRef'], 'topic');
      expect(call.args['filePath'], 'file.txt');
      expect(call.args['includedRefs'], ['topic']);
      expect(call.args['limit'], 200);
    },
  );

  test(
    'favorites never expand to all branches and merged labels are filtered',
    () async {
      backend.sourceBranches = ['main', 'merged', 'topic'];
      final record = tab(.gitHistory, {
        workspaceTabGitHistoryFavoritesOnlyPayloadKey: true,
        workspaceTabGitHistoryMergedBranchVisibilityPayloadKey:
            'hideMergedNames',
        workspaceTabGitHistoryMergedIntoRefPayloadKey: 'main',
      });
      expect(await read(record), contains('no favorite branches'));
      expect(backend.calls.where((c) => c.method == 'history'), isEmpty);
      final prefs = WorkbenchViewPrefs.defaults.copyWith(
        favoriteBranchesByRepository: {
          branchFavoritesScopeKey('p', null): {'topic', 'gone'},
        },
      );
      final text = await read(record, prefs: prefs);
      expect(text, contains('Ref: main'));
      expect(text, isNot(contains('Ref: merged')));
      expect(
        backend.calls
            .singleWhere((c) => c.method == 'history')
            .args['includedRefs'],
        ['topic'],
      );
    },
  );

  test(
    'working-tree area and file revision and pinned commit are exact',
    () async {
      final area = tab(.gitDiff, {
        workspaceTabFilePathPayloadKey: 'file.txt',
        workspaceTabGitDiffScopePayloadKey: 'file',
        workspaceTabGitDiffAreaPayloadKey: GitChangeArea.staged.key,
      });
      expect(await read(area), contains('+needle'));
      expect(
        backend.calls.singleWhere((c) => c.method == 'diff').args['area'],
        GitChangeArea.staged,
      );
      final revision = tab(.gitDiff, {
        workspaceTabFilePathPayloadKey: 'file.txt',
        workspaceTabGitDiffSourcePayloadKey: 'fileRevision',
        workspaceTabGitDiffCommitOidPayloadKey: head,
      });
      expect(await read(revision), contains('+needle'));
      expect(
        backend.calls
            .singleWhere((c) => c.method == 'fileRevisionDiff')
            .args['revisionOid'],
        head,
      );
      final commit = tab(.gitDiff, {
        workspaceTabFilePathPayloadKey: 'file.txt',
        workspaceTabGitDiffSourcePayloadKey: 'commit',
        workspaceTabGitDiffCommitOidPayloadKey: head,
        workspaceTabGitDiffParentOidPayloadKey: base,
        workspaceTabGitDiffOldPathPayloadKey: 'old.txt',
      });
      expect(await read(commit), contains('+needle'));
      final call = backend.calls.singleWhere((c) => c.method == 'commitDiff');
      expect(call.args['commitOid'], head);
      expect(call.args['parentOid'], base);
      expect(call.args['oldPath'], 'old.txt');
    },
  );

  test(
    'working-tree all scope bounds changed paths and preserves whitespace mode',
    () async {
      backend.gitStatusResult = GitStatusResult(
        entries: List.generate(
          20,
          (i) => GitChangeEntry(
            path: 'file$i.txt',
            area: .unstaged,
            status: .modified,
          ),
        ),
      );
      backend.gitDiffAllPageResult = GitDiffPage(files: patch.files);
      final record = tab(.gitDiff, {workspaceTabGitDiffScopePayloadKey: 'all'});
      final prefs = WorkbenchViewPrefs.defaults.copyWith(
        gitDiffWhitespaceMode: 'ignoreAll',
      );
      final text = await read(record, prefs: prefs);
      expect(text, contains('Loaded preview truncated'));
      final page = backend.calls.singleWhere((c) => c.method == 'diffAllPage');
      expect(page.args['filePaths'], List.generate(16, (i) => 'file$i.txt'));
      expect(page.args['whitespaceMode'], GitDiffWhitespaceMode.ignoreAll);
      expect(backend.calls.where((c) => c.method == 'diffAll'), isEmpty);
    },
  );

  test(
    'branch comparison bounds patch previews and rejects changed SHA pair',
    () async {
      final record = tab(.gitDiff, {
        workspaceTabGitDiffSourcePayloadKey: 'branchCompare',
        workspaceTabGitDiffCommitOidPayloadKey: head,
        workspaceTabGitDiffParentOidPayloadKey: base,
      });
      expect(await read(record), isNull);
      expect(backend.calls.where((c) => c.method == 'commitDiff'), isEmpty);
      backend.compareRangeResult = GitCommitCompareResult(
        summary: GitCommitCompareSummary(
          commitOid: head,
          parentOid: base,
          compareRef: head,
          baseRef: base,
          changedFiles: 6,
          status: .ready,
        ),
        entries: List.generate(
          6,
          (i) => GitCommitChangeEntry(path: 'file$i.txt', status: .modified),
        ),
      );
      final text = await read(record);
      expect(text, contains('file5.txt'));
      expect(text, contains('preview not included'));
      expect(backend.calls.where((c) => c.method == 'commitDiff').length, 4);
    },
  );

  test('invalid nested root, foreign parent repository and stale result fail closed', () async {
    expect(
      await read(
        tab(.gitHistory, {workspaceTabGitDiffRootPayloadKey: '../outside'}),
      ),
      isNull,
    );
    expect(
      await read(
        tab(.gitHistory, {workspaceTabGitDiffRootPayloadKey: 'C:/outside'}),
      ),
      isNull,
    );
    await Directory(p.join(root.path, 'nested')).create();
    backend.repositoryRootResult = root.path;
    expect(
      await read(
        tab(.gitHistory, {workspaceTabGitDiffRootPayloadKey: 'nested'}),
      ),
      isNull,
    );
    expect(backend.calls.where((c) => c.method == 'history'), isEmpty);
    final pending = Completer<GitHistoryResult>();
    backend.gitHistoryResultQueue.add(pending.future);
    final request = read(tab(.gitHistory, {}));
    while (!backend.calls.any((c) => c.method == 'history')) {
      await Future<void>.delayed(const Duration(milliseconds: 1));
    }
    live = false;
    pending.complete(history);
    expect(await request, isNull);
  });

  test(
    'mounted branch parent blocks fallback even before any patch is ready',
    () {
      final registry = McpGitDiffRegistry();
      final parent = Object();
      final child = Object();
      registry.markSurface('w', 'tab', parent);
      expect(registry.hasRegistration('w', 'tab'), isTrue);
      expect(registry.snapshot('w', 'tab'), isNull);
      registry.register('w', 'tab', child, () => 'loaded patch');
      expect(registry.snapshot('w', 'tab')?.text, 'loaded patch');
      registry.unregister('w', 'tab', child);
      expect(registry.hasRegistration('w', 'tab'), isTrue);
      registry.unmarkSurface('w', 'tab', parent);
      expect(registry.hasRegistration('w', 'tab'), isFalse);
    },
  );
}
