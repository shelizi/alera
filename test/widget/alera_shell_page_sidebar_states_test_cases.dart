part of 'alera_shell_page_suite.dart';

class _RecordingT2ShellController extends _ShellTestWorkbenchController {
  _RecordingT2ShellController(WorkbenchState initialState)
    : super(initialState);

  final moves = <({String from, String to, String tabId})>[];

  @override
  Future<String> transferTerminalTab({
    required Workspace source,
    required Workspace destination,
    required String tabId,
    String? targetGroupId,
  }) async {
    moves.add((from: source.id, to: destination.id, tabId: tabId));
    return 'widget-transfer-receipt';
  }
}

void _registerAleraShellSidebarStateTests() {
  testWidgets('the Global Agents button counts results nobody has seen', (
    tester,
  ) async {
    final seeded = _linkedWorkbenchState();
    final workspaceId = seeded.workspacesByProject.values.first.first.id;
    final now = DateTime.utc(2026, 12, 26);
    await _pumpShell(
      tester,
      state: seeded.copyWith(
        tabsByWorkspace: {
          ...seeded.tabsByWorkspace,
          workspaceId: [
            ...?seeded.tabsByWorkspace[workspaceId],
            WorkspaceTabRecord(
              id: 'ended-agent',
              workspaceId: workspaceId,
              title: 'Ended Agent',
              createdAt: now,
              updatedAt: now,
            ),
          ],
        },
      ),
    );
    final badge = find.byKey(const Key('global-agents-badge'));
    expect(tester.widget<Badge>(badge).isLabelVisible, isFalse);

    final activity = ProviderScope.containerOf(tester.element(badge))
        .read(agentActivityControllerProvider.notifier);
    AgentActivityEntry entry({int readAt = 0}) => AgentActivityEntry(
      tabId: 'ended-agent',
      sessionId: 'ended-session',
      agentType: AgentType.codex,
      finishedAt: 10,
      readAt: readAt,
    );
    activity.replace([entry()], (_, _) async => null);
    await tester.pump();
    expect(
      find.descendant(of: badge, matching: find.text('1')),
      findsOneWidget,
    );
    activity.replace([entry(readAt: 10)], (_, _) async => null);
    await tester.pump();
    expect(tester.widget<Badge>(badge).isLabelVisible, isFalse);
  });

  testWidgets(
    'narrow context rail survives expansion and restores saved width',
    (tester) async {
      final seeded = _linkedWorkbenchState();
      final prefs = seeded.viewPrefs.copyWith(
        sidebarWidth: 300,
        rightSidebarVisible: false,
        rightSidebarWidth: 480,
      );
      // 300 left + 360 center + 6 resize + 114 available right.
      await tester.binding.setSurfaceSize(const Size(780, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final harness = await _pumpShell(
        tester,
        state: seeded.copyWith(viewPrefs: prefs),
      );
      final sidebar = find.byType(WorkspaceContextSidebar);
      final content = find.byKey(
        const ValueKey<String>('workspace-context-sidebar-content'),
      );
      Finder railButton(String label) =>
          find.descendant(of: sidebar, matching: find.byTooltip(label));
      expect(sidebar, findsOneWidget);
      expect(content, findsNothing);
      await tester.tap(railButton('Expand panel'));
      await tester.pumpAndSettle();
      expect(sidebar, findsOneWidget);
      expect(content, findsNothing);
      expect(harness.controller.state.viewPrefs.rightSidebarVisible, isTrue);
      await tester.tap(railButton('Search'));
      await tester.pumpAndSettle();
      expect(
        harness.controller.state.viewPrefs.activeContextPanelTab,
        WorkbenchContextPanelTab.search,
      );
      expect(harness.controller.state.viewPrefs.rightSidebarVisible, isTrue);
      expect(harness.controller.state.viewPrefs.rightSidebarWidth, 480);

      await tester.binding.setSurfaceSize(const Size(1280, 900));
      await tester.pumpAndSettle();
      expect(content, findsOneWidget);
      expect(tester.getSize(content).width, 480);
      await tester.binding.setSurfaceSize(const Size(780, 900));
      await tester.pumpAndSettle();
      expect(sidebar, findsOneWidget);
      expect(content, findsNothing);
      expect(harness.controller.state.viewPrefs.rightSidebarWidth, 480);
      // Cancel the requested expansion while still constrained.
      await tester.tap(railButton('Collapse panel'));
      await tester.pumpAndSettle();
      expect(harness.controller.state.viewPrefs.rightSidebarVisible, isFalse);
      await tester.binding.setSurfaceSize(const Size(1280, 900));
      await tester.pumpAndSettle();
      expect(sidebar, findsOneWidget);
      expect(content, findsNothing);
      expect(railButton('Expand panel'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'T2 sidebar drop passes the existing Tab to its chosen workspace',
    (tester) async {
      final state = _linkedWorkbenchState(linkedExpanded: true);
      final controller = _RecordingT2ShellController(state);
      await _pumpShell(
        tester,
        state: state,
        controller: controller,
        terminalTransferAvailable: true,
      );
      const dragged = WorkbenchTabDragData(
        workspaceId: 'workspace-1',
        sourceGroupId: 'main',
        tabId: 'tab-1',
        kind: WorkspaceTabKind.terminal,
        sourceHostId: 'local',
      );
      final destinationTarget = tester.widget<DragTarget<WorkbenchTabDragData>>(
        find
            .ancestor(
              of: find.text('Feature login'),
              matching: find.byType(DragTarget<WorkbenchTabDragData>),
            )
            .first,
      );
      final details = DragTargetDetails<WorkbenchTabDragData>(
        data: dragged,
        offset: Offset.zero,
      );
      expect(destinationTarget.onWillAcceptWithDetails!(details), isTrue);
      destinationTarget.onAcceptWithDetails!(details);
      await tester.pump();
      expect(controller.moves, [
        (from: 'workspace-1', to: 'workspace-2', tabId: 'tab-1'),
      ]);
    },
  );

  testWidgets(
    'T2 sidebar drop is disabled when the Host does not advertise support',
    (tester) async {
      await _pumpShell(
        tester,
        state: _linkedWorkbenchState(linkedExpanded: true),
      );
      const dragged = WorkbenchTabDragData(
        workspaceId: 'workspace-1',
        sourceGroupId: 'main',
        tabId: 'tab-1',
        kind: WorkspaceTabKind.terminal,
        sourceHostId: 'local',
      );
      final destinationTarget = tester.widget<DragTarget<WorkbenchTabDragData>>(
        find
            .ancestor(
              of: find.text('Feature login'),
              matching: find.byType(DragTarget<WorkbenchTabDragData>),
            )
            .first,
      );
      expect(
        destinationTarget.onWillAcceptWithDetails!(
          DragTargetDetails<WorkbenchTabDragData>(
            data: dragged,
            offset: Offset.zero,
          ),
        ),
        isFalse,
      );
    },
  );
  testWidgets('inactive workspaces with terminal tabs show active dots', (
    tester,
  ) async {
    await _pumpShell(tester, state: _linkedWorkbenchState());

    final dots = tester
        .widgetList<AleraStatusDot>(
          find.descendant(
            of: find.byType(ProjectWorkbenchSidebar),
            matching: find.byType(AleraStatusDot),
          ),
        )
        .toList();

    expect(dots, hasLength(2));
    expect(dots.map((dot) => dot.active), <bool>[true, true]);
  });

  testWidgets('inactive workspaces without terminal tabs keep muted dots', (
    tester,
  ) async {
    final seeded = _linkedWorkbenchState();
    final state = seeded.copyWith(
      tabsByWorkspace: <String, List<WorkspaceTabRecord>>{
        'workspace-1': seeded.tabsFor('workspace-1'),
        'workspace-2': const <WorkspaceTabRecord>[],
      },
    );

    await _pumpShell(tester, state: state);

    List<AleraStatusDot> sidebarDots() => tester
        .widgetList<AleraStatusDot>(
          find.descendant(
            of: find.byType(ProjectWorkbenchSidebar),
            matching: find.byType(AleraStatusDot),
          ),
        )
        .toList();

    // Not Active starts folded, so only the open workspace is listed.
    expect(sidebarDots().map((dot) => dot.active), <bool>[true]);

    await tester.tap(find.text('Not Active'));
    await tester.pumpAndSettle();
    expect(sidebarDots().map((dot) => dot.active), <bool>[true, false]);
  });

  testWidgets('workspace agent icons toggle expanded rows', (tester) async {
    final harness = await _pumpShell(
      tester,
      state: _stackedWorkbenchState(),
      agentStatuses: <String, AgentStatusEntry>{
        'tab-1': _agentStatusEntry(
          terminalSessionId: 'tab-1',
          workspaceId: 'workspace-1',
          tabId: 'tab-1',
          state: .waiting,
          lastAssistantMessage: 'Needs input',
        ),
        'tab-2': _agentStatusEntry(
          terminalSessionId: 'tab-2',
          workspaceId: 'workspace-1',
          tabId: 'tab-2',
          state: .waiting,
          lastAssistantMessage: 'Ready to continue',
        ),
      },
    );

    expect(find.byType(WorkspaceAgentIconStrip), findsOneWidget);
    expect(find.text('Needs input'), findsNothing);
    expect(find.text('Ready to continue'), findsNothing);

    await tester.tap(find.byTooltip('Show Agent Runs'));
    await tester.pumpAndSettle();

    expect(
      harness.controller.state.viewPrefs.expandedWorkspaceIds.contains(
        'workspace-1',
      ),
      isTrue,
    );
    expect(find.byType(WorkspaceAgentIconStrip), findsOneWidget);
    expect(find.text('Needs input'), findsOneWidget);
    expect(find.text('Ready to continue'), findsOneWidget);

    await tester.tap(find.byTooltip('Hide Agent Runs'));
    await tester.pumpAndSettle();

    expect(
      harness.controller.state.viewPrefs.expandedWorkspaceIds.contains(
        'workspace-1',
      ),
      isFalse,
    );
    expect(find.text('Needs input'), findsNothing);
    expect(find.text('Ready to continue'), findsNothing);
  });

  testWidgets('selecting a workspace does not expand agent rows', (
    tester,
  ) async {
    final harness = await _pumpShell(
      tester,
      state: _linkedWorkbenchState(),
      agentStatuses: <String, AgentStatusEntry>{
        'tab-2': _agentStatusEntry(
          terminalSessionId: 'tab-2',
          workspaceId: 'workspace-2',
          tabId: 'tab-2',
          state: .waiting,
        ),
      },
    );

    await tester.tap(find.text('Feature login'));
    await tester.pumpAndSettle();

    expect(harness.controller.state.activeWorkspaceId, 'workspace-2');
    expect(
      harness.controller.state.viewPrefs.expandedWorkspaceIds.contains(
        'workspace-2',
      ),
      isFalse,
    );
  });

  testWidgets('workspace removal dialog omits branch details when blank', (
    tester,
  ) async {
    final seeded = _linkedWorkbenchState(linkedExpanded: true);
    final workspaces = seeded.workspacesFor('project-1');
    final branchlessState = seeded.copyWith(
      workspacesByProject: <String, List<Workspace>>{
        'project-1': <Workspace>[
          workspaces.first,
          workspaces.last.copyWith(branch: ''),
        ],
      },
    );

    await _pumpShell(tester, state: branchlessState);

    await tester.tapAt(
      tester.getCenter(find.text('Feature login').first),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove'));
    await tester.pumpAndSettle();

    expect(
      find.textContaining(
        'This permanently deletes the worktree folder of "Feature login"',
      ),
      findsOneWidget,
    );
    expect(find.textContaining('and its commits are kept'), findsNothing);
  });

  testWidgets('workspace branch metadata omits base branch labels', (
    tester,
  ) async {
    await _pumpShell(tester, state: _linkedWorkbenchState());

    // Count only workspace-tray branch glyphs: the shell now also renders
    // a separate active-branch glyph outside the workspace metadata tray.
    expect(find.byKey(const Key('workspace-tray-branch')), findsNWidgets(2));
    expect(
      find.byWidgetPredicate(
        (widget) => widget is Tooltip && widget.message == 'feature/login',
      ),
      findsOneWidget,
    );
    expect(
      find.byWidgetPredicate(
        (widget) => widget is Tooltip && widget.message == 'main',
      ),
      findsOneWidget,
    );
    expect(find.textContaining('Base:'), findsNothing);
  });

  testWidgets('project header tap toggles the collapsed project state', (
    tester,
  ) async {
    final harness = await _pumpShell(
      tester,
      state: _linkedWorkbenchState(linkedExpanded: true),
    );

    await tester.tap(find.text('Alera').last);
    await tester.pumpAndSettle();

    expect(
      harness.controller.state.viewPrefs.collapsedProjectIds,
      contains('project-1'),
    );
  });

  testWidgets('folder projects describe their workspaces as local folders', (
    tester,
  ) async {
    final now = DateTime.utc(2026, 5, 22);
    final project = Project(
      id: 'project-folder',
      name: 'Notes',
      repoPath: '/repo/notes',
      createdAt: now,
      updatedAt: now,
      kind: .folder,
    );
    final workspace = Workspace(
      id: 'workspace-folder',
      projectId: project.id,
      name: 'Notes',
      branch: '',
      path: project.repoPath,
      createdAt: now,
      updatedAt: now,
      kind: .main,
      status: .active,
    );

    await _pumpShell(
      tester,
      state: WorkbenchState(
        projects: <Project>[project],
        workspacesByProject: <String, List<Workspace>>{
          project.id: <Workspace>[workspace],
        },
        activeProjectId: project.id,
        activeWorkspaceId: workspace.id,
        bootstrapped: true,
      ),
    );

    expect(
      find.byWidgetPredicate(
        (widget) => widget is Tooltip && widget.message == 'Local Folder',
      ),
      findsOneWidget,
    );
    expect(
      find.descendant(
        of: find.byType(ProjectWorkbenchSidebar),
        matching: find.byIcon(AleraIcons.gitBranch),
      ),
      findsOneWidget,
    );
    expect(
      find.descendant(
        of: find.byType(ProjectWorkbenchSidebar),
        matching: find.byTooltip('Source Control'),
      ),
      findsNothing,
    );
    expect(
      find.descendant(
        of: find.byType(WorkspaceContextSidebar),
        matching: find.byTooltip('Source Control'),
      ),
      findsOneWidget,
    );
  });

  testWidgets(
    'flat workspace grouping shows project folder icons with tooltips',
    (tester) async {
      await _pumpShell(
        tester,
        state: _linkedWorkbenchState(linkedExpanded: true).copyWith(
          viewPrefs: WorkbenchViewPrefs.defaults.copyWith(
            groupBy: .none,
            expandedWorkspaceIds: <String>{'workspace-1', 'workspace-2'},
          ),
        ),
      );

      expect(find.text('Main'), findsOneWidget);
      expect(find.text('Feature login'), findsOneWidget);
      expect(find.byKey(const Key('workspace-tray-project')), findsNWidgets(2));
      expect(find.byIcon(AleraIcons.folderSpecial), findsNWidgets(2));
      expect(
        find.byWidgetPredicate(
          (widget) => widget is Tooltip && widget.message == 'Alera',
        ),
        findsNWidgets(2),
      );
    },
  );

  testWidgets('workspace rows show tags and children in the icon tray', (
    tester,
  ) async {
    final seeded = _linkedWorkbenchState(linkedExpanded: true);
    final workspaces = seeded.workspacesFor('project-1');
    final parent = workspaces.first.copyWith(childCount: 1);
    final child = workspaces.last.copyWith(
      parentWorkspaceId: parent.id,
      tagNames: const <String>['frontend', 'review', 'qa', 'ux'],
    );

    await _pumpShell(
      tester,
      state: seeded.copyWith(
        workspacesByProject: <String, List<Workspace>>{
          'project-1': <Workspace>[parent, child],
        },
      ),
    );

    expect(find.text('#frontend'), findsNothing);
    expect(find.byKey(const Key('workspace-tray-tags')), findsOneWidget);
    expect(
      find.byWidgetPredicate(
        (widget) =>
            widget is Tooltip && widget.message == 'frontend, review, qa, ux',
      ),
      findsOneWidget,
    );
    expect(find.text('Child'), findsNothing);
    expect(find.text('1 Child'), findsNothing);
    expect(find.text('1 child'), findsNothing);
    expect(find.byTooltip('Remove Workspace'), findsNothing);
    expect(find.byKey(const Key('workspace-tray-children')), findsOneWidget);
    expect(find.byIcon(AleraIcons.workspaceChildren), findsOneWidget);
    expect(find.byTooltip('Hide Child Workspaces'), findsOneWidget);
  });

  testWidgets('collapse all closes projects, child workspaces, and agents', (
    tester,
  ) async {
    final seeded = _linkedWorkbenchState(linkedExpanded: true);
    final workspaces = seeded.workspacesFor('project-1');
    final parent = workspaces.first.copyWith(childCount: 1);
    final child = workspaces.last.copyWith(parentWorkspaceId: parent.id);
    final state = seeded.copyWith(
      workspacesByProject: <String, List<Workspace>>{
        'project-1': <Workspace>[parent, child],
      },
      viewPrefs: seeded.viewPrefs.copyWith(
        expandedWorkspaceIds: <String>{parent.id, child.id},
      ),
    );
    final harness = await _pumpShell(tester, state: state);

    await tester.tap(find.byTooltip('Collapse All'));
    await tester.pumpAndSettle();

    expect(
      harness.controller.state.viewPrefs.collapsedProjectIds,
      contains('project-1'),
    );
    expect(
      harness.controller.state.viewPrefs.collapsedParentWorkspaceIds,
      contains(parent.id),
    );
    expect(
      harness.controller.state.viewPrefs.expandedWorkspaceIds,
      isNot(contains(parent.id)),
    );
    expect(
      harness.controller.state.viewPrefs.expandedWorkspaceIds,
      isNot(contains(child.id)),
    );

    await tester.tap(find.byTooltip('Expand All'));
    await tester.pumpAndSettle();

    expect(
      harness.controller.state.viewPrefs.collapsedProjectIds,
      isNot(contains('project-1')),
    );
    expect(
      harness.controller.state.viewPrefs.collapsedParentWorkspaceIds,
      isNot(contains(parent.id)),
    );
    expect(
      harness.controller.state.viewPrefs.expandedWorkspaceIds,
      containsAll(<String>[parent.id, child.id]),
    );
  });

  testWidgets(
    'expand all opens collapsed projects despite hidden agent state',
    (tester) async {
      final seeded = _linkedWorkbenchState(linkedExpanded: true);
      final workspaces = seeded.workspacesFor('project-1');
      final parent = workspaces.first.copyWith(childCount: 1);
      final child = workspaces.last.copyWith(parentWorkspaceId: parent.id);
      final state = seeded.copyWith(
        workspacesByProject: <String, List<Workspace>>{
          'project-1': <Workspace>[parent, child],
        },
        viewPrefs: seeded.viewPrefs.copyWith(
          collapsedProjectIds: <String>{'project-1'},
          collapsedParentWorkspaceIds: <String>{parent.id},
          expandedWorkspaceIds: <String>{parent.id, child.id},
        ),
      );
      final harness = await _pumpShell(tester, state: state);

      await tester.tap(find.byTooltip('Expand All'));
      await tester.pumpAndSettle();

      expect(
        harness.controller.state.viewPrefs.collapsedProjectIds,
        isNot(contains('project-1')),
      );
      expect(
        harness.controller.state.viewPrefs.collapsedParentWorkspaceIds,
        isNot(contains(parent.id)),
      );
      expect(
        harness.controller.state.viewPrefs.expandedWorkspaceIds,
        containsAll(<String>[parent.id, child.id]),
      );
    },
  );

  for (final mode
      in <
        ({
          WorkbenchSortBy projects,
          WorkbenchSortBy worktrees,
          bool projectGrip,
          bool workspaceGrip,
        })
      >[
        (
          projects: WorkbenchSortBy.name,
          worktrees: WorkbenchSortBy.recent,
          projectGrip: false,
          workspaceGrip: false,
        ),
        (
          projects: WorkbenchSortBy.manual,
          worktrees: WorkbenchSortBy.recent,
          projectGrip: true,
          workspaceGrip: false,
        ),
        (
          projects: WorkbenchSortBy.activity,
          worktrees: WorkbenchSortBy.manual,
          projectGrip: false,
          workspaceGrip: true,
        ),
        (
          projects: WorkbenchSortBy.manual,
          worktrees: WorkbenchSortBy.manual,
          projectGrip: true,
          workspaceGrip: true,
        ),
      ]) {
    testWidgets('sidebar reorder grips follow independent sort modes: '
        '${mode.projects.name}/${mode.worktrees.name}', (tester) async {
      final seeded = _linkedWorkbenchState();
      await _pumpShell(
        tester,
        state: seeded.copyWith(
          viewPrefs: seeded.viewPrefs.copyWith(
            projectSort: mode.projects,
            workspaceSort: mode.worktrees,
          ),
        ),
      );
      await tester.pumpAndSettle();
      Finder gripFor(String kind) => find.byWidgetPredicate((widget) {
        final key = widget.key;
        return widget is LongPressDraggable &&
            key is ValueKey<String> &&
            key.value.startsWith('sidebar-reorder-handle:') &&
            key.value.contains('_SidebarOrderKind.$kind:');
      });
      expect(
        gripFor('project'),
        mode.projectGrip ? findsWidgets : findsNothing,
      );
      expect(
        gripFor('workspace'),
        mode.workspaceGrip ? findsWidgets : findsNothing,
      );
    });
  }

  _registerAleraShellSidebarFeedbackTests();
}
