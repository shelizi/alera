import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/shell/presentation/alera_shell_page.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';

void main() {
  Workspace buildWorkspace({String branch = 'main'}) {
    final now = DateTime.utc(2026, 12, 23);
    return Workspace(
      id: 'ws-1',
      projectId: 'project-1',
      name: 'Main',
      path: '/repo',
      branch: branch,
      kind: .main,
      status: .active,
      createdAt: now,
      updatedAt: now,
    );
  }

  FakeGitBackend buildGit({String branch = 'main'}) {
    return FakeGitBackend()
      ..sourceBranches = <String>[branch]
      ..headBranch = branch
      ..currentBranchesByPath['/repo'] = branch;
  }

  Future<void> pumpControl(
    WidgetTester tester, {
    required FakeGitBackend git,
    required Workspace workspace,
    VoidCallback? onOpenCommitGraph,
    double? width,
  }) async {
    final control = WorkspaceBranchStatusBarControl(
      workspace: workspace,
      sourceControlScope: WorkspaceSourceControlScope(
        workspaceId: workspace.id,
        workspacePath: workspace.path,
        path: workspace.path,
      ),
      onSwitchBranch: (_) async {},
      onOpenCommitGraph: onOpenCommitGraph,
    );
    await tester.pumpWidget(
      ProviderScope(
        overrides: [gitBackendProvider.overrideWithValue(git)],
        child: MaterialApp(
          supportedLocales: supportedAleraLocales,
          localizationsDelegates: const <LocalizationsDelegate<dynamic>>[
            AleraLocalizationsDelegate(),
            ...GlobalMaterialLocalizations.delegates,
          ],
          home: Scaffold(
            body: Align(
              alignment: Alignment.bottomRight,
              child: width == null
                  ? control
                  : SizedBox(width: width, child: control),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('hides Git Graph button when callback is omitted', (
    tester,
  ) async {
    await pumpControl(tester, git: buildGit(), workspace: buildWorkspace());

    expect(
      find.byKey(const ValueKey<String>('workspace-branch-status')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey<String>('workspace-git-graph-status')),
      findsNothing,
    );
  });

  testWidgets('opens Git Graph without opening the branch menu', (
    tester,
  ) async {
    var opened = 0;
    await pumpControl(
      tester,
      git: buildGit(),
      workspace: buildWorkspace(),
      onOpenCommitGraph: () => opened += 1,
    );

    final graphButton = find.byKey(
      const ValueKey<String>('workspace-git-graph-status'),
    );
    expect(graphButton, findsOneWidget);
    await tester.tap(graphButton);
    await tester.pumpAndSettle();

    expect(opened, 1);
    expect(
      find.byKey(const ValueKey<String>('workspace-branch-menu')),
      findsNothing,
    );
  });

  testWidgets('truncates branch name before squeezing out Git Graph button', (
    tester,
  ) async {
    const longBranch = 'feature/very-long-branch-name-for-narrow-status-bar';
    var opened = 0;
    await pumpControl(
      tester,
      git: buildGit(branch: longBranch),
      workspace: buildWorkspace(branch: longBranch),
      onOpenCommitGraph: () => opened += 1,
      width: 108,
    );

    expect(tester.takeException(), isNull);
    final graphButton = find.byKey(
      const ValueKey<String>('workspace-git-graph-status'),
    );
    expect(graphButton, findsOneWidget);
    await tester.tap(graphButton);
    await tester.pumpAndSettle();
    expect(opened, 1);
    expect(
      find.byKey(const ValueKey<String>('workspace-branch-menu')),
      findsNothing,
    );
  });
}
