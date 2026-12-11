// Run directly with Dart to verify the immutable comparison cache without
// initializing Flutter's native assets or the widget test runner.
import 'package:alera/src/features/workbench/application/workspace_git_branch_compare_cache.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';

void check(bool condition, String description) {
  if (!condition) throw StateError(description);
  print('PASS: $description');
}

GitCommitCompareResult snapshot(String head, String? parent) =>
    GitCommitCompareResult(
      summary: GitCommitCompareSummary(
        commitOid: head,
        parentOid: parent,
        compareRef: head,
        baseRef: parent ?? 'empty-tree',
        changedFiles: 1,
        status: .ready,
      ),
      entries: const [GitCommitChangeEntry(path: 'file.dart', status: .added)],
    );

Future<void> main() async {
  final cache = WorkspaceGitBranchCompareCache();
  final root = snapshot('root', null);
  final child = snapshot('child', 'root');
  var snapshotLoads = 0;
  Future<GitCommitCompareResult> rootQuery() => cache.snapshot(
    path: '/repo',
    baseOid: null,
    headOid: 'root',
    load: () async {
      ++snapshotLoads;
      return root;
    },
  );
  await Future.wait([rootQuery(), rootQuery()]);
  check(
    identical(await rootQuery(), root) && snapshotLoads == 1,
    'Root commit snapshot deduplicates concurrent and repeated queries',
  );
  const all = GitDiffResult(files: []);
  final file = GitDiffResult(
    files: const [
      GitDiffFile(
        path: 'file.dart',
        area: .staged,
        status: .added,
        lines: [GitDiffLine.addition('+value')],
      ),
    ],
  );
  var diffLoads = 0;
  Future<GitDiffResult> query(String? path, GitDiffResult result) => cache.diff(
    key: ('/repo', 'root', null, path, null),
    whitespaceMode: .normal,
    load: () async {
      ++diffLoads;
      return result;
    },
  );
  await query(null, all);
  await query('file.dart', file);
  check(
    identical(await query(null, all), all) &&
        identical(await query('file.dart', file), file) &&
        diffLoads == 2,
    'All changes and single-file scopes have independent resident cache keys',
  );
  final resident = cache.residentDiffs(
    path: '/repo',
    commitOid: 'root',
    parentOid: null,
    whitespaceMode: .normal,
  );
  check(
    resident?.length == 2 &&
        identical(resident?[(null, null)], all) &&
        identical(resident?[('file.dart', null)], file),
    'Root comparison exposes only its exact resident diff scopes',
  );
  cache.selectedPath = 'file.dart';
  cache.showAllChanges = true;
  cache.acceptSnapshot('/repo', child);
  check(
    cache.residentDiffs(
          path: '/repo',
          commitOid: 'root',
          parentOid: null,
          whitespaceMode: .normal,
        ) ==
        null,
    'Updating pinned revisions invalidates old root diff entries',
  );
  check(
    cache
                .residentDiffs(
                  path: '/repo',
                  commitOid: 'child',
                  parentOid: 'root',
                  whitespaceMode: .normal,
                )
                ?.isEmpty ==
            true &&
        cache.selectedPath == 'file.dart' &&
        cache.showAllChanges,
    'New revision starts with empty diffs and preserves the view selection',
  );
  cache.acceptSnapshot('/repo', root);
  check(
    identical(await rootQuery(), root) && snapshotLoads == 1,
    'Explicitly accepted root snapshots can be reused without another query',
  );
  print('6/6 committed comparison cache smoke checks passed.');
}
