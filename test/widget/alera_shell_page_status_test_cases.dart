part of 'alera_shell_page_suite.dart';

void _registerAleraShellStatusTests() {
  testWidgets(
    'status branch menu is searchable, hierarchical, and switches branches',
    (tester) async {
      final backend = FakeGitBackend()
        ..sourceBranches = <String>[
          'feature/auth/login',
          'feature/auth/logout',
          'main',
          'origin/main',
          'release/2026/q4',
        ]
        ..remotesByName = <String, String?>{
          'origin': 'https://example.com/repo.git',
        };
      final switched = <String>[];
      final now = DateTime.utc(2026, 10, 8);
      final workspace = Workspace(
        id: 'branch-workspace',
        projectId: 'project-1',
        name: 'Main',
        branch: 'main',
        path: '/tmp/project',
        createdAt: now,
        updatedAt: now,
        kind: .main,
        status: .active,
      );
      final scope = WorkspaceSourceControlScope(
        workspaceId: workspace.id,
        workspacePath: workspace.path,
        path: workspace.path,
      );

      await tester.pumpWidget(
        ProviderScope(
          overrides: [gitBackendProvider.overrideWithValue(backend)],
          child: MaterialApp(
            home: Scaffold(
              body: Align(
                alignment: Alignment.bottomRight,
                child: WorkspaceBranchStatusBarControl(
                  workspace: workspace,
                  sourceControlScope: scope,
                  onSwitchBranch: (branch) async => switched.add(branch),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('main'), findsOneWidget);
      await tester.tap(
        find.byKey(const ValueKey<String>('workspace-branch-status')),
      );
      await tester.pumpAndSettle();

      expect(find.text('feature'), findsOneWidget);
      expect(find.text('auth'), findsOneWidget);
      expect(find.text('login'), findsOneWidget);
      expect(find.text('logout'), findsOneWidget);
      expect(find.text('origin'), findsNothing);
      expect(
        tester.getTopLeft(find.text('auth')).dx,
        greaterThan(tester.getTopLeft(find.text('feature')).dx),
      );
      expect(
        tester.getTopLeft(find.text('login')).dx,
        greaterThan(tester.getTopLeft(find.text('auth')).dx),
      );

      await tester.enterText(
        find.byKey(const ValueKey<String>('workspace-branch-search')),
        'logout',
      );
      await tester.pumpAndSettle();

      expect(find.text('feature'), findsOneWidget);
      expect(find.text('auth'), findsOneWidget);
      expect(find.text('login'), findsNothing);
      final logoutOption = find.byKey(
        const ValueKey('workspace-branch-option:feature/auth/logout'),
      );
      expect(logoutOption, findsOneWidget);

      await tester.tap(logoutOption);
      await tester.pumpAndSettle();
      expect(switched, <String>['feature/auth/logout']);
    },
  );

  testWidgets(
    'shell activates native Agent hook, Host forwarder and installer',
    (WidgetTester tester) async {
      var starts = 0;

      await _pumpShell(
        tester,
        state: _stackedWorkbenchState(),
        onAgentHookInstallerCoordinatorStarted: () => starts += 1,
      );

      expect(starts, 1);
      // The real Shell must instantiate these side-effect providers; testing
      // their classes in isolation cannot catch a missing ref.watch().
      final container = ProviderScope.containerOf(
        tester.element(find.byType(AleraShellPage)),
      );
      expect(
        container.exists(agentHookReceiverLifecycleCoordinatorProvider),
        isTrue,
      );
      expect(container.exists(agentStatusHostForwarderProvider), isTrue);

      // Dispose the Shell (and its long-lived coordinators) before the widget
      // test framework checks for leaked timers.
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
    },
  );
}
