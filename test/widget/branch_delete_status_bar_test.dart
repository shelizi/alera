import 'package:alera/src/features/shell/presentation/alera_shell_page.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';

void main() {
  testWidgets('deletes another branch after one confirmation', (tester) async {
    final git = _backend();
    await _openBranchMenu(tester, git, 'feature');
    await _chooseDelete(tester, 'feature');
    expect(find.text('Delete Branch?'), findsOneWidget);
    expect(_deletes(git), isEmpty);
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(_deletes(git), <Object?>[false]);
  });

  testWidgets('cancel keeps the branch', (tester) async {
    final git = _backend();
    await _openBranchMenu(tester, git, 'feature');
    await _chooseDelete(tester, 'feature');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(_deletes(git), isEmpty);
  });

  testWidgets('unmerged branch needs a second confirmation', (tester) async {
    final git = _backend()
      ..deleteBranchError = const GitConflictException('not fully merged');
    await _openBranchMenu(tester, git, 'feature');
    await _chooseDelete(tester, 'feature');
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(find.text('Force Delete Branch?'), findsOneWidget);
    expect(_deletes(git), <Object?>[false]);
    git.deleteBranchError = null;
    await tester.tap(find.text('Delete Forcefully'));
    await tester.pumpAndSettle();
    expect(_deletes(git), <Object?>[false, true]);
  });

  testWidgets('other failures never offer to force', (tester) async {
    final git = _backend()..failingBranchDeletes.add('feature');
    await _openBranchMenu(tester, git, 'feature');
    await _chooseDelete(tester, 'feature');
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(find.text('Force Delete Branch?'), findsNothing);
    expect(_deletes(git), <Object?>[false]);
  });

  testWidgets('the current branch cannot be deleted', (tester) async {
    final git = _backend();
    await _openBranchMenu(tester, git, 'main');
    await _chooseDelete(tester, 'main');
    expect(find.text('Delete Branch?'), findsNothing);
    expect(_deletes(git), isEmpty);
  });
}

FakeGitBackend _backend() => FakeGitBackend()
  ..sourceBranches = <String>['main', 'feature']
  ..headBranch = 'main'
  ..currentBranchesByPath['/repo'] = 'main';

List<Object?> _deletes(FakeGitBackend git) => <Object?>[
  for (final call in git.calls)
    if (call.method == 'deleteBranch') call.args['force'],
];

Future<void> _chooseDelete(WidgetTester tester, String branch) async {
  await tester.tap(find.byKey(ValueKey('workspace-branch-delete:$branch')));
  await tester.pumpAndSettle();
}

Future<void> _openBranchMenu(
  WidgetTester tester,
  FakeGitBackend git,
  String branch,
) async {
  final now = DateTime.utc(2026, 12, 24);
  final workspace = Workspace(
    id: 'source-id',
    projectId: 'project-id',
    name: 'Source',
    path: '/repo',
    branch: 'main',
    kind: .main,
    status: .active,
    createdAt: now,
    updatedAt: now,
  );
  await tester.pumpWidget(
    ProviderScope(
      overrides: [gitBackendProvider.overrideWithValue(git)],
      child: MaterialApp(
        home: Scaffold(
          body: Align(
            alignment: Alignment.bottomRight,
            child: WorkspaceBranchStatusBarControl(
              workspace: workspace,
              sourceControlScope: WorkspaceSourceControlScope(
                workspaceId: workspace.id,
                workspacePath: '/repo',
                path: '/repo',
              ),
              onSwitchBranch: (_) async {},
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
  await tester.pumpAndSettle();
  await tester.tap(
    find.byKey(ValueKey('workspace-branch-option:$branch')),
    buttons: kSecondaryMouseButton,
  );
  await tester.pumpAndSettle();
}
