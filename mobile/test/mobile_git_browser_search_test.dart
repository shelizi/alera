import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_browser_search.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_history_refs.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const commits = [
    MobileWorkspaceGitCommit(
      id: 'abc123',
      summary: 'Improve runtime',
      message: '修復終端機',
      author: 'Alice',
      timestamp: 1,
      parents: [],
    ),
    MobileWorkspaceGitCommit(
      id: 'def456',
      summary: 'Fix graph',
      message: 'Update branch graph',
      author: 'Bob',
      timestamp: 2,
      parents: ['abc123'],
    ),
  ];
  const files = [
    MobileWorkspaceGitChangedFile(
      relativePath: 'src/new.dart',
      oldPath: 'src/old.dart',
      newPath: 'src/new.dart',
      status: 'renamed',
    ),
    MobileWorkspaceGitChangedFile(
      relativePath: 'src/editor.dart',
      status: 'modified',
    ),
    MobileWorkspaceGitChangedFile(relativePath: '測試.dart', status: 'added'),
  ];
  test('commit search matches full message, author, SHA and multiple literal terms', () {
    expect(filterMobileGitCommits(commits, '  ALICE 修復 '), [commits.first]);
    expect(filterMobileGitCommits(commits, 'DEF456 graph'), [commits.last]);
    expect(filterMobileGitCommits(commits, '.*'), isEmpty);
    expect(filterMobileGitCommits(commits, '  '), same(commits));
  });
  test('changed file search matches old rename path and preserves comparison order', () {
    expect(filterMobileGitChangedFiles(files, 'renamed OLD.dart'), [
      files.first,
    ]);
    expect(filterMobileGitChangedFiles(files, 'src'), files.take(2));
    expect(filterMobileGitChangedFiles(files, '測試'), [files.last]);
    expect(filterMobileGitChangedFiles(files, 'missing'), isEmpty);
  });

  test(
    'changed-file memo narrows candidates and resets on replacement comparison',
    () {
      final rows = List<MobileWorkspaceGitChangedFile>.unmodifiable(
        List.generate(
          200,
          (i) => MobileWorkspaceGitChangedFile(
            relativePath: i < 10 ? 'src/target-$i.dart' : 'other/file-$i.dart',
            status: i == 4 ? 'renamed' : 'modified',
            oldPath: i == 4 ? 'src/舊檔.dart' : null,
          ),
        ),
      );
      final search = MobileGitChangedFileSearch();
      final first = search.filter(rows, 'target');
      expect(first.length, 10);
      expect(search.lastScannedRows, 200);
      expect(search.filter(rows, ' TARGET target '), same(first));
      expect(search.lastScannedRows, 0);
      final next = search.filter(rows, 'target renamed 舊檔');
      expect(next, [rows[4]]);
      expect(search.lastScannedRows, 10);
      for (final query in ['src', 'other', '.*', '', 'modified file-199']) {
        expect(
          search.filter(rows, query),
          filterMobileGitChangedFiles(rows, query),
        );
      }
      final replaced = [
        const MobileWorkspaceGitChangedFile(
          relativePath: 'new/target.dart',
          status: 'added',
        ),
      ];
      expect(search.filter(replaced, 'target'), replaced);
      expect(search.lastScannedRows, 1);
      expect(search.filter(replaced, ''), same(replaced));
      final large = [
        MobileWorkspaceGitChangedFile(
          relativePath: 'x' * (MobileGitChangedFileSearch.maxCodeUnits + 1),
          status: 'added',
        ),
      ];
      expect(search.filter(large, 'added'), large);
      expect(search.cachedCodeUnits, 0);
    },
  );
  test('changed file status is an exact filter combined with path search', () {
    const allFiles = [
      ...files,
      MobileWorkspaceGitChangedFile(
        relativePath: 'src/removed.dart',
        status: 'deleted',
      ),
      MobileWorkspaceGitChangedFile(
        relativePath: 'src/copy.dart',
        status: 'copied',
      ),
      MobileWorkspaceGitChangedFile(
        relativePath: 'src/other.dart',
        status: 'future-status',
      ),
    ];
    expect(filterMobileGitChangedFiles(allFiles, ''), same(allFiles));
    for (final status in MobileGitChangedFileStatus.values.skip(1)) {
      expect(
        filterMobileGitChangedFiles(allFiles, '', status: status),
        allFiles.where((file) => file.status == status.name),
      );
    }
    expect(
      filterMobileGitChangedFiles(
        allFiles,
        'OLD.dart',
        status: MobileGitChangedFileStatus.renamed,
      ),
      [files.first],
    );
    expect(
      filterMobileGitChangedFiles(
        allFiles,
        'OLD.dart',
        status: MobileGitChangedFileStatus.modified,
      ),
      isEmpty,
    );
    expect(filterMobileGitChangedFiles(allFiles, 'future-status'), [
      allFiles.last,
    ]);
  });

  test('incremental commit search narrows candidates and broadens exactly', () {
    final loaded = List<MobileWorkspaceGitCommit>.generate(
      1000,
      (index) => MobileWorkspaceGitCommit(
        id: 'commit-$index',
        summary: index < 10 ? 'target graph $index' : 'other $index',
        message: index < 10 ? '修復終端機' : 'unrelated',
        author: 'Alice',
        timestamp: index,
        parents: const [],
      ),
    );
    final search = MobileGitCommitSearch();
    final first = search.filter(loaded, 'target');
    expect(first.length, 10);
    expect(search.lastScannedRows, 1000);
    expect(search.cachedRows, 1000);
    final next = search.filter(loaded, 'target 修復');
    expect(next, filterMobileGitCommits(loaded, 'target 修復'));
    expect(search.lastScannedRows, 10);
    final exact = search.filter(loaded, 'target 修復 3');
    expect(exact, filterMobileGitCommits(loaded, 'target 修復 3'));
    expect(exact.single, same(loaded[3]));
    expect(search.lastScannedRows, 10);
    for (final query in ['other', 'ALICE', 'target', '.*', '', 'graph 2']) {
      expect(
        search.filter(loaded, query),
        filterMobileGitCommits(loaded, query),
      );
    }
    expect(search.filter(loaded, ' '), same(loaded));
    final revised = [loaded[0], loaded[2], ...loaded.skip(10)];
    expect(search.filter(revised, 'target'), [loaded[0], loaded[2]]);
    expect(search.cachedRows, revised.length);
    search.clear();
    expect(search.cachedRows, 0);
    expect(search.cachedCodeUnits, 0);
  });

  test(
    'unchanged query scans only new commits on append, prepend, and rewrite',
    () {
      MobileWorkspaceGitCommit make(int index, {String? summary}) =>
          MobileWorkspaceGitCommit(
            id: 'commit-$index',
            summary: summary ?? (index.isEven ? 'target graph' : 'other'),
            message: 'message',
            author: 'Alice',
            timestamp: index,
            parents: const [],
          );
      final rows = List.generate(1000, make);
      final first = List<MobileWorkspaceGitCommit>.unmodifiable(rows.take(900));
      final full = List<MobileWorkspaceGitCommit>.unmodifiable(rows);
      final search = MobileGitCommitSearch();
      final initial = search.filter(first, 'graph target');
      expect(search.lastScannedRows, 900);
      expect(search.filter(first, ' TARGET graph GRAPH '), same(initial));
      expect(search.lastScannedRows, 0);
      final appended = search.filter(full, 'target graph');
      expect(appended, filterMobileGitCommits(full, 'target graph'));
      expect(search.lastScannedRows, 100);
      final reordered = List<MobileWorkspaceGitCommit>.unmodifiable([
        ...full.skip(900),
        ...full.take(900),
      ]);
      expect(
        search.filter(reordered, 'target graph'),
        filterMobileGitCommits(reordered, 'target graph'),
      );
      expect(search.lastScannedRows, 0);
      final changed = List<MobileWorkspaceGitCommit>.unmodifiable([
        make(1001),
        make(900, summary: 'replacement no match'),
        ...reordered.skip(1).take(998),
      ]);
      final result = search.filter(changed, 'target graph');
      expect(result, filterMobileGitCommits(changed, 'target graph'));
      expect(search.lastScannedRows, 2);
      expect(result.any((row) => row.id == 'commit-900'), isFalse);
      expect(
        search.filter(changed, 'other'),
        filterMobileGitCommits(changed, 'other'),
      );
      expect(search.lastScannedRows, 1000);
    },
  );

  test('reference labels are reused across pages and invalidated by exact metadata', () {
    const local = MobileWorkspaceGitRef(
      name: 'main',
      commitId: 'abc123',
      remote: false,
      favorite: true,
    );
    const remote = MobileWorkspaceGitRef(
      name: 'origin/main',
      commitId: 'abc123',
      remote: true,
    );
    const older = MobileWorkspaceGitRef(
      name: 'older',
      commitId: 'def456',
      remote: false,
    );
    final cache = MobileGitHistoryRefs();
    MobileWorkspaceGitHistory history(
      List<MobileWorkspaceGitCommit> rows,
      List<MobileWorkspaceGitRef> refs,
    ) => MobileWorkspaceGitHistory(branch: 'main', commits: rows, refs: refs);
    cache.update(history([commits.first], [local, remote, older]));
    expect(cache.hasRefs, isTrue);
    expect(cache.unloaded, 1);
    final label = cache.labelFor('abc123')!;
    expect(label.label, '★ main · origin/main');
    expect(label.tooltip, 'Local: main\nRemote: origin/main');
    expect(cache.labelFor('missing'), isNull);
    expect(cache.labelFor('abc123'), same(label));
    cache.update(history(commits, [local, remote, older]));
    expect(cache.unloaded, 0);
    expect(cache.labelFor('abc123'), same(label));
    expect(cache.labelFor('def456')!.label, 'older');
    cache.update(
      history(commits, [
        remote,
        const MobileWorkspaceGitRef(
          name: 'main',
          commitId: 'abc123',
          remote: false,
        ),
      ]),
    );
    expect(cache.labelFor('abc123')!.label, 'origin/main · main');
    expect(cache.labelFor('abc123'), isNot(same(label)));
    expect(cache.labelFor('def456'), isNull);
    cache.clear();
    expect(cache.hasRefs, isFalse);
    expect(cache.unloaded, 0);
    expect(cache.labelFor('abc123'), isNull);
  });

  test('large messages cannot exceed the search text budget', () {
    final search = MobileGitCommitSearch();
    final large = List<MobileWorkspaceGitCommit>.generate(
      1000,
      (index) => MobileWorkspaceGitCommit(
        id: 'large-$index',
        summary: 'Subject $index',
        message: 'x' * 8192,
        author: 'Tester',
        timestamp: index,
        parents: const [],
      ),
    );
    expect(search.filter(large, 'Tester').length, 1000);
    expect(search.cachedRows, lessThan(1000));
    expect(
      search.cachedCodeUnits,
      lessThanOrEqualTo(MobileGitCommitSearch.maxCodeUnits),
    );
    expect(search.filter(large, 'Subject 999').single, same(large.last));
  });
}
