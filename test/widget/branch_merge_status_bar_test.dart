import 'package:alera/src/features/shell/presentation/alera_shell_page.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_merge_conflict_models.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';

void main() {
  testWidgets(
    'right-click existing branch navigates to Worktree without checkout',
    (tester) async {
      final git = FakeGitBackend()
        ..sourceBranches = <String>['main', 'feature/existing']
        ..headBranch = 'main'
        ..currentBranchesByPath['/repo'] = 'main';
      final now = DateTime.utc(2026, 11, 9);
      final main = Workspace(
        id: 'main-workspace',
        projectId: 'project-id',
        name: 'Main',
        path: '/repo',
        branch: 'main',
        kind: .main,
        status: .active,
        createdAt: now,
        updatedAt: now,
      );
      final linked = main.copyWith(
        id: 'linked-workspace',
        name: 'Existing Worktree',
        kind: WorkspaceKind.linked,
        branch: 'feature/existing',
        path: '/repo-linked',
      );
      final workbench = WorkbenchState(
        workspacesByProject: <String, List<Workspace>>{
          'project-id': <Workspace>[main, linked],
        },
        activeWorkspaceId: main.id,
      );
      final requestedBranches = <String>[];
      var navigated = false;
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            gitBackendProvider.overrideWithValue(git),
            workbenchControllerProvider.overrideWithValue(workbench),
          ],
          child: MaterialApp(
            home: Scaffold(
              body: StatefulBuilder(
                builder: (context, update) => navigated
                    ? const SizedBox.shrink()
                    : Align(
                        alignment: Alignment.bottomRight,
                        child: WorkspaceBranchStatusBarControl(
                          workspace: main,
                          sourceControlScope: WorkspaceSourceControlScope(
                            workspaceId: main.id,
                            workspacePath: main.path,
                            path: main.path,
                          ),
                          onSwitchBranch: (branch) async {
                            requestedBranches.add(branch);
                            update(() => navigated = true);
                          },
                        ),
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
        find.byKey(const ValueKey('workspace-branch-option:feature/existing')),
        buttons: kSecondaryMouseButton,
      );
      await tester.pumpAndSettle();
      expect(find.text('Switch to Worktree'), findsOneWidget);
      expect(find.text('Switch to Branch'), findsNothing);
      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-switch:feature/existing')),
      );
      await tester.pumpAndSettle();
      expect(requestedBranches, <String>['feature/existing']);
      expect(
        find.byKey(const ValueKey('workspace-branch-status')),
        findsNothing,
      );
      expect(
        git.calls.where((call) => call.method == 'checkoutBranch'),
        isEmpty,
      );
    },
  );

  testWidgets('right-click rename updates the selected local branch in place', (
    tester,
  ) async {
    final git = FakeGitBackend()
      ..sourceBranches = <String>['main', 'feature/old']
      ..headBranch = 'main'
      ..currentBranchesByPath['/repo'] = 'main';
    final now = DateTime.utc(2026, 11, 4);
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
    final renames = <(String, String)>[];
    var switches = 0;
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
                onSwitchBranch: (_) async => switches++,
                onRenameBranch: (oldBranch, newBranch) async {
                  renames.add((oldBranch, newBranch));
                  git.sourceBranches = <String>['main', newBranch];
                },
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
      find.byKey(const ValueKey('workspace-branch-option:feature/old')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('workspace-branch-rename:feature/old')),
    );
    await tester.pumpAndSettle();
    expect(find.text('Rename Branch'), findsOneWidget);
    await tester.enterText(find.byType(TextField).last, 'feature/new');
    await tester.tap(find.text('Rename'));
    await tester.pumpAndSettle();

    expect(renames, [('feature/old', 'feature/new')]);
    expect(switches, 0);
    expect(find.text('feature/new'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('workspace-branch-option:feature/new')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('workspace-branch-option:feature/old')),
      findsNothing,
    );
  });

  testWidgets('right-click rename accepts current branch and cancel is safe', (
    tester,
  ) async {
    final git = FakeGitBackend()
      ..sourceBranches = <String>['main', 'feature']
      ..headBranch = 'main'
      ..currentBranchesByPath['/repo'] = 'main';
    final now = DateTime.utc(2026, 11, 4);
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
    final renames = <(String, String)>[];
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
                onRenameBranch: (oldBranch, newBranch) async {
                  renames.add((oldBranch, newBranch));
                  git.sourceBranches = <String>['feature', newBranch];
                  git.currentBranchesByPath['/repo'] = newBranch;
                },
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
      find.byKey(const ValueKey('workspace-branch-option:main')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('workspace-branch-rename:main')),
      findsOneWidget,
    );
    await tester.tap(
      find.byKey(const ValueKey('workspace-branch-rename:main')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(renames, isEmpty);

    await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('workspace-branch-option:main')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('workspace-branch-rename:main')),
    );
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'trunk');
    await tester.tap(find.text('Rename'));
    await tester.pumpAndSettle();

    expect(renames, [('main', 'trunk')]);
    expect(find.text('trunk'), findsOneWidget);
  });

  testWidgets(
    'right click compares target branch without switching or merging',
    (tester) async {
      final git = FakeGitBackend()
        ..sourceBranches = <String>['main', 'feature']
        ..headBranch = 'feature';
      final now = DateTime.utc(2026, 11, 2);
      final sourceWorkspace = Workspace(
        id: 'source-id',
        projectId: 'project-id',
        name: 'Source',
        path: '/repo',
        branch: 'feature',
        kind: .main,
        status: .active,
        createdAt: now,
        updatedAt: now,
      );
      final compared = <String>[];
      final switched = <String>[];
      await tester.pumpWidget(
        ProviderScope(
          overrides: [gitBackendProvider.overrideWithValue(git)],
          child: MaterialApp(
            home: Scaffold(
              body: Align(
                alignment: Alignment.bottomRight,
                child: WorkspaceBranchStatusBarControl(
                  workspace: sourceWorkspace,
                  sourceControlScope: WorkspaceSourceControlScope(
                    workspaceId: sourceWorkspace.id,
                    workspacePath: '/repo',
                    path: '/repo',
                  ),
                  onSwitchBranch: (branch) async => switched.add(branch),
                  onCompareWithCurrentBranch: (branch) async =>
                      compared.add(branch),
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
        find.byKey(const ValueKey('workspace-branch-option:feature')),
        buttons: kSecondaryMouseButton,
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(
          const ValueKey('workspace-branch-compare-with-current:feature'),
        ),
        findsNothing,
      );
      await tester.tap(find.text('Copy Branch Name'));
      await tester.pumpAndSettle();

      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-option:main')),
        buttons: kSecondaryMouseButton,
      );
      await tester.pumpAndSettle();
      final compareMenu = find.byKey(
        const ValueKey('workspace-branch-compare-with-current:main'),
      );
      expect(compareMenu, findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-branch-merge-to:main')),
        findsOneWidget,
      );
      await tester.tap(compareMenu);
      await tester.pumpAndSettle();

      expect(compared, ['main']);
      expect(switched, isEmpty);
      expect(
        git.calls.where((call) => call.method == 'createWorktree'),
        isEmpty,
      );
      expect(git.calls.where((call) => call.method == 'mergeRef'), isEmpty);
      expect(
        git.calls.where((call) => call.method == 'checkoutBranch'),
        isEmpty,
      );
    },
  );

  testWidgets(
    'right click Pull and Push target selected branch without switching',
    (tester) async {
      final git = FakeGitBackend()
        ..sourceBranches = <String>['main', 'feature']
        ..headBranch = 'main';
      final now = DateTime.utc(2026, 11, 5);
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
      var switches = 0;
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
                  onSwitchBranch: (_) async => switches++,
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
        find.byKey(const ValueKey('workspace-branch-option:feature')),
        buttons: kSecondaryMouseButton,
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-pull:feature')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-option:feature')),
        buttons: kSecondaryMouseButton,
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-push:feature')),
      );
      await tester.pumpAndSettle();
      expect(switches, 0);
      expect(
        git.calls.where((call) => call.method == 'pullBranch').single.args,
        {'path': '/repo', 'branch': 'feature'},
      );
      expect(
        git.calls.where((call) => call.method == 'pushBranch').single.args,
        {'path': '/repo', 'branch': 'feature'},
      );
      expect(
        git.calls.where((call) => call.method == 'checkoutBranch'),
        isEmpty,
      );
    },
  );

  testWidgets('right click merges selected branch into current checkout only', (
    tester,
  ) async {
    final git = FakeGitBackend()
      ..sourceBranches = <String>['feature', 'main']
      ..headBranch = 'main'
      ..currentBranchesByPath['/repo'] = 'main';
    final now = DateTime.utc(2026, 11, 2);
    final sourceWorkspace = Workspace(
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
    var switches = 0;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [gitBackendProvider.overrideWithValue(git)],
        child: MaterialApp(
          home: Scaffold(
            body: Align(
              alignment: Alignment.bottomRight,
              child: WorkspaceBranchStatusBarControl(
                workspace: sourceWorkspace,
                sourceControlScope: WorkspaceSourceControlScope(
                  workspaceId: sourceWorkspace.id,
                  workspacePath: '/repo',
                  path: '/repo',
                ),
                onSwitchBranch: (_) async => switches += 1,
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
      find.byKey(const ValueKey('workspace-branch-option:main')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('workspace-branch-merge-to:main')),
      findsNothing,
    );
    await tester.tap(find.text('Copy Branch Name'));
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey('workspace-branch-option:feature')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    final mergeMenu = find.byKey(
      const ValueKey('workspace-branch-merge-to:feature'),
    );
    expect(mergeMenu, findsOneWidget);
    expect(find.text('Merge into Current Branch'), findsOneWidget);
    await tester.tap(mergeMenu);
    await tester.pumpAndSettle();
    expect(find.text('Merge feature into main?'), findsOneWidget);
    await tester.tap(find.text('Merge'));
    await tester.pumpAndSettle();

    expect(switches, 0);
    expect(git.calls.where((call) => call.method == 'mergeRef').single.args, {
      'path': '/repo',
      'ref': 'feature',
    });
    expect(
      git.calls.where(
        (call) =>
            call.method == 'createWorktree' ||
            call.method == 'listWorktrees' ||
            call.method == 'checkoutBranch',
      ),
      isEmpty,
    );
  });

  testWidgets(
    'right click merge auto-opens conflict resolver when merge conflicts remain',
    (tester) async {
      tester.view.physicalSize = const Size(1280, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final git = FakeGitBackend()
        ..sourceBranches = <String>['feature', 'main']
        ..headBranch = 'main'
        ..currentBranchesByPath['/repo'] = 'main'
        ..mergeRefError = const GitConflictException('conflict')
        ..mergeInProgressResult = true
        ..mergeConflictedPathsResult = <String>['lib/conflict.dart']
        ..mergeConflictPreviews['lib/conflict.dart'] =
            const GitMergeConflictPreview(
              base: 'base\n',
              ours: 'main\n',
              theirs: 'feature\n',
              worktree:
                  '<<<<<<< HEAD\nmain\n=======\nfeature\n>>>>>>> feature\n',
            );
      final now = DateTime.utc(2026, 12, 23);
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
        find.byKey(const ValueKey('workspace-branch-option:feature')),
        buttons: kSecondaryMouseButton,
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-merge-to:feature')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Merge'));
      await tester.pumpAndSettle();

      expect(find.text('Resolve Merge Conflicts'), findsOneWidget);
      expect(find.text('feature -> main'), findsOneWidget);
      expect(find.text('conflict.dart'), findsOneWidget);
    },
  );
}
