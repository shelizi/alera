import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';
import 'workspace_git_history_surface_test_harness.dart';

void main() {
  testWidgets('many refs on one commit never cover the author', (tester) async {
    final backend = gitHistoryBackend(<GitHistoryItem>[
      gitHistoryCommit(
        'abc123',
        parents: <String>[],
        subject: 'Crowded Commit',
        author: 'Tester',
        references: <GitHistoryItemRef>[
          for (var i = 0; i < 9; i++)
            GitHistoryItemRef(
              id: 'refs/heads/feature/branch-$i',
              name: 'feature/branch-$i',
              revision: 'abc123',
              category: GitHistoryRefCategory.branches,
            ),
        ],
      ),
    ]);
    await _pump(tester, backend);

    final author = tester.getRect(find.text('Tester'));
    final hidden = find.byKey(
      const ValueKey<String>('git-history-hidden-refs'),
    );
    expect(hidden, findsOneWidget);
    expect(tester.getRect(hidden).right, lessThanOrEqualTo(author.left));
    for (var i = 0; i < 9; i++) {
      final badge = find.text('feature/branch-$i');
      if (badge.evaluate().isNotEmpty) {
        expect(tester.getRect(badge).right, lessThanOrEqualTo(author.left));
      }
    }
    expect(find.text('Crowded Commit'), findsOneWidget);

    // A folded ref keeps its actions.
    await tester.tap(hidden);
    await tester.pumpAndSettle();
    await tester.tap(find.text('feature/branch-8'));
    await tester.pumpAndSettle();
    expect(find.text('Copy Branch Name'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('refresh keeps the commit in view', (tester) async {
    List<GitHistoryItem> commits(int from, int to) => <GitHistoryItem>[
      for (var i = from; i < to; i++)
        gitHistoryCommit(
          'commit-$i',
          parents: <String>['commit-${i + 1}'],
          subject: 'Subject $i',
          author: 'Tester',
          references: const <GitHistoryItemRef>[],
        ),
    ];
    final backend = gitHistoryBackend(commits(10, 70));
    await _pump(tester, backend);
    final list = find.byType(ListView);
    await tester.drag(list, const Offset(0, -600));
    await tester.pumpAndSettle();
    final top = tester.getTopLeft(find.text('Subject 40')).dy;

    // Two commits were made in the meantime.
    backend.gitHistoryResult = gitHistoryResult(commits(8, 70));
    await tester.tap(find.byTooltip('Refresh Commits'));
    await tester.pump();
    expect(find.text('Subject 40'), findsOneWidget);
    await tester.pumpAndSettle();

    expect(tester.getTopLeft(find.text('Subject 40')).dy, closeTo(top, 0.5));
  });
}

Future<void> _pump(WidgetTester tester, FakeGitBackend backend) async {
  final tab = gitHistoryTab();
  await pumpGitHistorySurface(
    tester,
    backend: backend,
    repository: GitHistoryFakeWorkbenchRepository()..tabs.add(tab),
  );
  await tester.pumpAndSettle();
}
