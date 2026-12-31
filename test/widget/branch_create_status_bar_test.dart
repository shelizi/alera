import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/shell/presentation/alera_shell_page.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';
import 'workspace_git_history_surface_test_harness.dart';

void main() {
  Workspace buildWorkspace({String branch = 'main'}) {
    final now = DateTime.utc(2026, 12, 23);
    return Workspace(
      id: 'source-id',
      projectId: 'project-id',
      name: 'Source',
      path: '/repo',
      branch: branch,
      kind: .main,
      status: .active,
      createdAt: now,
      updatedAt: now,
    );
  }

  FakeGitBackend buildGit() {
    return FakeGitBackend()
      ..sourceBranches = <String>['main']
      ..headBranch = 'main'
      ..currentBranchesByPath['/repo'] = 'main'
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        headMessage: 'initial',
      );
  }

  Future<void> pumpControl(
    WidgetTester tester, {
    required FakeGitBackend git,
    required Workspace workspace,
    required Future<void> Function(String branch) onSwitchBranch,
    WorkbenchState? workbenchState,
    Locale? locale,
  }) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: <dynamic>[
          gitBackendProvider.overrideWithValue(git),
          if (workbenchState != null)
            workbenchControllerProvider.overrideWithValue(workbenchState),
        ].cast(),
        child: MaterialApp(
          locale: locale,
          supportedLocales: supportedAleraLocales,
          localizationsDelegates: const <LocalizationsDelegate<dynamic>>[
            AleraLocalizationsDelegate(),
            ...GlobalMaterialLocalizations.delegates,
          ],
          home: Scaffold(
            body: Align(
              alignment: Alignment.bottomRight,
              child: WorkspaceBranchStatusBarControl(
                workspace: workspace,
                sourceControlScope: WorkspaceSourceControlScope(
                  workspaceId: workspace.id,
                  workspacePath: workspace.path,
                  path: workspace.path,
                ),
                onSwitchBranch: onSwitchBranch,
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('creates and switches to a new local branch from status menu', (
    tester,
  ) async {
    final toasts = captureAleraToasts();
    final git = buildGit();
    final workspace = buildWorkspace();
    final switched = <String>[];

    await pumpControl(
      tester,
      git: git,
      workspace: workspace,
      onSwitchBranch: (branch) async {
        switched.add(branch);
        git.sourceBranches.add(branch);
        git.headBranch = branch;
        git.currentBranchesByPath['/repo'] = branch;
      },
    );

    await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
    await tester.pumpAndSettle();
    expect(
      tester.getSize(find.byKey(const ValueKey('workspace-branch-menu'))),
      const Size(288, 300),
    );
    await tester.tap(find.byKey(const ValueKey('workspace-branch-create')));
    await tester.pumpAndSettle();

    expect(find.text('Current Branch: main'), findsOneWidget);
    final submit = find.byKey(const ValueKey('workspace-branch-create-submit'));
    expect(tester.widget<FilledButton>(submit).onPressed, isNull);

    await tester.enterText(
      find.byKey(const ValueKey('workspace-branch-create-name')),
      'feat/status-create',
    );
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(submit).onPressed, isNotNull);

    await tester.tap(submit);
    await tester.pumpAndSettle();

    expect(switched, <String>['feat/status-create']);
    expect(
      git.calls
          .where((call) => call.method == 'createBranchAtCommit')
          .single
          .args,
      <String, Object?>{
        'path': '/repo',
        'commitId': 'HEAD',
        'branch': 'feat/status-create',
        'checkout': false,
      },
    );
    expect(find.text('feat/status-create'), findsOneWidget);
    expect(
      toasts.last.message,
      'Created and switched to local branch feat/status-create',
    );
  });

  testWidgets(
    'unchecking switch creates branch even when working tree is dirty',
    (tester) async {
      final toasts = captureAleraToasts();
      final git = buildGit()
        ..gitStatusResult = const GitStatusResult(
          entries: <GitChangeEntry>[
            GitChangeEntry(
              path: 'dirty.dart',
              area: GitChangeArea.unstaged,
              status: GitChangeStatus.modified,
            ),
          ],
        );
      final workspace = buildWorkspace();
      final switched = <String>[];

      await pumpControl(
        tester,
        git: git,
        workspace: workspace,
        onSwitchBranch: (branch) async => switched.add(branch),
      );

      await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('workspace-branch-create')));
      await tester.pumpAndSettle();

      await tester.enterText(
        find.byKey(const ValueKey('workspace-branch-create-name')),
        'feat/keep-main',
      );
      await tester.pumpAndSettle();

      final submit = find.byKey(
        const ValueKey('workspace-branch-create-submit'),
      );
      expect(tester.widget<FilledButton>(submit).onPressed, isNull);
      expect(
        find.text(
          'Save, commit, or stash working tree changes before switching, or clear "Switch After Creating".',
        ),
        findsOneWidget,
      );

      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-create-switch')),
      );
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(submit).onPressed, isNotNull);

      await tester.tap(submit);
      await tester.pumpAndSettle();

      expect(switched, isEmpty);
      expect(
        git.calls.where((call) => call.method == 'createBranchAtCommit'),
        hasLength(1),
      );
      expect(find.text('main'), findsOneWidget);
      expect(toasts.last.message, 'Created local branch feat/keep-main');
    },
  );

  testWidgets('validates duplicate and invalid names before enabling submit', (
    tester,
  ) async {
    final git = buildGit()..invalidBranchNames.add('bad..name');
    final workspace = buildWorkspace();

    await pumpControl(
      tester,
      git: git,
      workspace: workspace,
      onSwitchBranch: (_) async {},
    );

    await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('workspace-branch-create')));
    await tester.pumpAndSettle();

    final nameField = find.byKey(
      const ValueKey('workspace-branch-create-name'),
    );
    final submit = find.byKey(const ValueKey('workspace-branch-create-submit'));

    await tester.enterText(nameField, 'main');
    await tester.pumpAndSettle();
    expect(
      find.text('Name already exists. Choose a different name.'),
      findsOneWidget,
    );
    expect(tester.widget<FilledButton>(submit).onPressed, isNull);

    await tester.enterText(nameField, 'bad..name');
    await tester.pumpAndSettle();
    expect(find.text('Enter a valid local branch name.'), findsOneWidget);
    expect(tester.widget<FilledButton>(submit).onPressed, isNull);
  });

  testWidgets('blocks opening dialog on unborn repo and conflict state', (
    tester,
  ) async {
    final toasts = captureAleraToasts();
    final git = buildGit()
      ..gitRepositoryStateResult = const GitRepositoryState(branch: 'main');
    final workspace = buildWorkspace();

    await pumpControl(
      tester,
      git: git,
      workspace: workspace,
      onSwitchBranch: (_) async {},
    );

    await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('workspace-branch-create')));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('workspace-branch-create-name')),
      findsNothing,
    );
    expect(toasts.last.message, 'A branch requires an existing commit.');

    git.gitRepositoryStateResult = const GitRepositoryState(
      branch: 'main',
      headMessage: 'initial',
      hasConflicts: true,
    );
    await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('workspace-branch-create')));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('workspace-branch-create-name')),
      findsNothing,
    );
    expect(
      toasts.last.message,
      'Finish the current Git operation before creating a branch.',
    );
  });

  testWidgets('reports partial outcome error when switch fails after create', (
    tester,
  ) async {
    final toasts = captureAleraToasts();
    final git = buildGit();
    final workspace = buildWorkspace();

    await pumpControl(
      tester,
      git: git,
      workspace: workspace,
      onSwitchBranch: (branch) async {
        git.sourceBranches.add(branch);
        throw StateError('checkout refused');
      },
    );

    await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('workspace-branch-create')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('workspace-branch-create-name')),
      'feat/partial',
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('workspace-branch-create-submit')),
    );
    await tester.pumpAndSettle();

    expect(find.text('main'), findsOneWidget);
    expect(
      toasts.last.message,
      'Created local branch feat/partial, but did not switch: Bad state: checkout refused',
    );
  });

  testWidgets('localizes create branch menu, dialog, and toast in zh_TW', (
    tester,
  ) async {
    final toasts = captureAleraToasts();
    final git = buildGit();
    final workspace = buildWorkspace();

    await pumpControl(
      tester,
      git: git,
      workspace: workspace,
      locale: const Locale('zh', 'TW'),
      onSwitchBranch: (branch) async {
        git.sourceBranches.add(branch);
        git.headBranch = branch;
        git.currentBranchesByPath['/repo'] = branch;
      },
    );

    await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
    await tester.pumpAndSettle();
    expect(find.text('新增本機分支'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('workspace-branch-create')));
    await tester.pumpAndSettle();
    expect(find.text('目前分支: main'), findsOneWidget);
    expect(find.text('新分支名稱'), findsOneWidget);
    expect(find.text('建立後切換至新分支'), findsOneWidget);
    expect(find.text('新分支會從目前的 Commit 建立。'), findsOneWidget);

    await tester.enterText(
      find.byKey(const ValueKey('workspace-branch-create-name')),
      'feat/zh-tw',
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('workspace-branch-create-submit')),
    );
    await tester.pumpAndSettle();

    expect(toasts.last.message, '已建立並切換至本機分支 feat/zh-tw');
  });

  testWidgets(
    'aborts creation if active workspace changed while dialog was open',
    (tester) async {
      final git = buildGit();
      final workspace = buildWorkspace();
      final other = workspace.copyWith(id: 'other-id', name: 'Other');
      final notifier = _TestWorkbenchNotifier(
        WorkbenchState(
          workspacesByProject: <String, List<Workspace>>{
            'project-id': <Workspace>[workspace, other],
          },
          activeWorkspaceId: workspace.id,
        ),
      );

      await tester.pumpWidget(
        ProviderScope(
          overrides: <dynamic>[
            gitBackendProvider.overrideWithValue(git),
            workbenchControllerProvider.overrideWith(() => notifier),
          ].cast(),
          child: MaterialApp(
            home: Scaffold(
              body: WorkspaceBranchStatusBarControl(
                workspace: workspace,
                sourceControlScope: WorkspaceSourceControlScope(
                  workspaceId: workspace.id,
                  workspacePath: workspace.path,
                  path: workspace.path,
                ),
                onSwitchBranch: (_) async {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('workspace-branch-create')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('workspace-branch-create-name')),
        'feat/stale-workspace',
      );
      await tester.pumpAndSettle();

      notifier.setActiveWorkspace(other.id);
      await tester.pump();
      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-create-submit')),
      );
      await tester.pumpAndSettle();

      expect(
        git.calls.where((call) => call.method == 'createBranchAtCommit'),
        isEmpty,
      );
    },
  );

  testWidgets(
    'blocks switching when an editor buffer is unsaved until saved or unchecked',
    (tester) async {
      final toasts = captureAleraToasts();
      final git = buildGit();
      final workspace = buildWorkspace();
      final now = DateTime.utc(2026, 12, 23);
      final tab = WorkspaceTabRecord(
        id: 'editor-tab-1',
        workspaceId: workspace.id,
        kind: WorkspaceTabKind.editor,
        title: 'untitled.txt',
        createdAt: now,
        updatedAt: now,
      );
      final editorSessions = EditorSessionRegistry();
      editorSessions.documentFor(tab.id).acceptUntitled('unsaved edits');
      final workbench = WorkbenchState(
        workspacesByProject: <String, List<Workspace>>{
          'project-id': <Workspace>[workspace],
        },
        tabsByWorkspace: <String, List<WorkspaceTabRecord>>{
          workspace.id: <WorkspaceTabRecord>[tab],
        },
        activeWorkspaceId: workspace.id,
      );
      final switched = <String>[];

      await tester.pumpWidget(
        ProviderScope(
          overrides: <dynamic>[
            gitBackendProvider.overrideWithValue(git),
            workbenchControllerProvider.overrideWithValue(workbench),
            editorSessionRegistryProvider.overrideWithValue(editorSessions),
          ].cast(),
          child: MaterialApp(
            home: Scaffold(
              body: WorkspaceBranchStatusBarControl(
                workspace: workspace,
                sourceControlScope: WorkspaceSourceControlScope(
                  workspaceId: workspace.id,
                  workspacePath: workspace.path,
                  path: workspace.path,
                ),
                onSwitchBranch: (branch) async {
                  switched.add(branch);
                  git.sourceBranches.add(branch);
                  git.headBranch = branch;
                  git.currentBranchesByPath['/repo'] = branch;
                },
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const ValueKey('workspace-branch-status')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('workspace-branch-create')));
      await tester.pumpAndSettle();

      await tester.enterText(
        find.byKey(const ValueKey('workspace-branch-create-name')),
        'feat/after-save',
      );
      await tester.pumpAndSettle();

      final submit = find.byKey(
        const ValueKey('workspace-branch-create-submit'),
      );
      expect(
        find.text('Save unsaved editor buffers before changing Git'),
        findsOneWidget,
      );
      expect(tester.widget<FilledButton>(submit).onPressed, isNull);

      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-create-switch')),
      );
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(submit).onPressed, isNotNull);

      await tester.tap(
        find.byKey(const ValueKey('workspace-branch-create-switch')),
      );
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(submit).onPressed, isNull);

      editorSessions.documentFor(tab.id).acceptUntitled('');
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(submit).onPressed, isNotNull);

      await tester.tap(submit);
      await tester.pumpAndSettle();

      expect(switched, <String>['feat/after-save']);
      expect(
        toasts.last.message,
        'Created and switched to local branch feat/after-save',
      );
    },
  );
}

class _TestWorkbenchNotifier extends WorkbenchController {
  _TestWorkbenchNotifier(this._initial);

  final WorkbenchState _initial;

  @override
  WorkbenchState build() => _initial;

  void setActiveWorkspace(String workspaceId) {
    state = state.copyWith(activeWorkspaceId: workspaceId);
  }
}
