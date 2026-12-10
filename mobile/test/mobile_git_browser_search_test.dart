import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_browser_search.dart';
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
