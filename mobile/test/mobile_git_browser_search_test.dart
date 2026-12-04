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
}
