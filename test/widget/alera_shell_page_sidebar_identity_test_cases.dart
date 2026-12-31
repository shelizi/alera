part of 'alera_shell_page_suite.dart';

const Key _statusGlyphKey = ValueKey<String>('workspace-status-glyph');

void _registerAleraShellSidebarIdentityTests() {
  testWidgets('Worktree names expose terminal path drags in automatic sort', (
    tester,
  ) async {
    final seeded = _linkedWorkbenchState(linkedExpanded: true);
    final state = seeded.copyWith(
      viewPrefs: seeded.viewPrefs.copyWith(workspaceSort: .name),
    );
    await _pumpShell(tester, state: state);
    for (final workspace in state.workspacesFor('project-1')) {
      final row = find.byKey(
        ValueKey<String>('workspace-row:regular:${workspace.id}'),
      );
      final source = find.descendant(
        of: row,
        matching: find.byType(TerminalPathDraggable<TerminalPathDragData>),
      );
      expect(source, findsOneWidget);
      expect(
        tester
            .widget<TerminalPathDraggable<TerminalPathDragData>>(source)
            .data
            .paths,
        [workspace.path],
      );
    }
  });

  testWidgets('titles of a project and an Agent can be dragged to a chat', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1440, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final state = _linkedWorkbenchState(linkedExpanded: true);
    await _pumpShell(
      tester,
      state: state,
      agentStatuses: {
        'tab-2': _agentStatusEntry(
          terminalSessionId: 'tab-2',
          workspaceId: 'workspace-2',
          tabId: 'tab-2',
          state: .waiting,
          lastAssistantMessage: 'Linked waiting',
        ),
      },
    );
    await _pumpShellTransitions(tester);
    final dragged = [
      for (final source
          in tester.widgetList<TerminalPathDraggable<SidebarPlaceDragData>>(
            find.byType(TerminalPathDraggable<SidebarPlaceDragData>),
          ))
        source.data.place,
    ];
    expect(dragged, [
      (projectId: 'project-1', workspaceId: null, tabId: null),
      (projectId: 'project-1', workspaceId: 'workspace-2', tabId: 'tab-2'),
    ]);

    // A pan up or down scrolls, and a click with a little drift still opens.
    final title = find.byType(TerminalPathDraggable<SidebarPlaceDragData>);
    for (final (by, kind) in [
      (const Offset(0, 40), PointerDeviceKind.touch),
      (const Offset(3, 0), PointerDeviceKind.mouse),
    ]) {
      final gesture = await tester.startGesture(
        tester.getCenter(title.last),
        kind: kind,
      );
      await gesture.moveBy(by);
      await tester.pump();
      expect(find.byType(SidebarDragLabel), findsNothing);
      await gesture.up();
      await _pumpShellTransitions(tester);
    }
    final gesture = await tester.startGesture(tester.getCenter(title.last));
    await gesture.moveBy(const Offset(30, 0));
    await tester.pump();
    expect(find.byType(SidebarDragLabel), findsOneWidget);
    await gesture.up();
    await _pumpShellTransitions(tester);
  });

  testWidgets('a workspace row keeps its element when rows reorder', (
    tester,
  ) async {
    // Rows sort by live agent activity, so without stable keys the list
    // re-matches elements by index and row content slides between them.
    final state = _stackedWorkbenchState();
    final harness = await _pumpShell(tester, state: state);
    final rowKey = ValueKey<String>(
      'workspace:all:${_firstWorkspaceId(state)}',
    );
    final before = tester.element(find.byKey(rowKey));

    harness.agentStatus.setEntries(<String, AgentStatusEntry>{
      'tab-2': _agentStatusEntry(
        terminalSessionId: 'tab-2',
        workspaceId: 'workspace-2',
        tabId: 'tab-2',
        state: .waiting,
      ),
    });
    await tester.pump();

    expect(identical(tester.element(find.byKey(rowKey)), before), isTrue);
  });

  testWidgets('a background tool update rebuilds only its sidebar row', (
    tester,
  ) async {
    // Keep enough room for both the sidebar and the active workbench.
    await tester.binding.setSurfaceSize(const Size(1440, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final seeded = _linkedWorkbenchState(linkedExpanded: true);
    final state = seeded.copyWith(
      viewPrefs: seeded.viewPrefs.copyWith(
        workspaceSort: .name,
        projectSort: .name,
      ),
    );
    final main = _agentStatusEntry(
      terminalSessionId: 'tab-1',
      workspaceId: 'workspace-1',
      tabId: 'tab-1',
      state: .waiting,
      lastAssistantMessage: 'Main waiting',
    );
    AgentStatusEntry linked(String message) => _agentStatusEntry(
      terminalSessionId: 'tab-2',
      workspaceId: 'workspace-2',
      tabId: 'tab-2',
      state: .waiting,
      lastAssistantMessage: message,
    );
    final harness = await _pumpShell(
      tester,
      state: state,
      agentStatuses: {'tab-1': main, 'tab-2': linked('Old message')},
    );
    await _pumpShellTransitions(tester);
    final mainRow = find.byKey(
      const ValueKey<String>('workspace-row:regular:workspace-1'),
    );
    final linkedRow = find.byKey(
      const ValueKey<String>('workspace-row:regular:workspace-2'),
    );
    final beforeMain = tester.widget(mainRow);
    final beforeLinked = tester.widget(linkedRow);
    await tester.pump();
    expect(tester.widget(mainRow), same(beforeMain));
    expect(tester.widget(linkedRow), same(beforeLinked));
    harness.agentStatus.setEntries({
      'tab-1': main,
      'tab-2': linked('New message'),
    });
    await tester.pump();
    expect(tester.widget(mainRow), same(beforeMain));
    expect(tester.widget(linkedRow), isNot(same(beforeLinked)));
    expect(find.text('New message'), findsOneWidget);
    expect(find.text('Old message'), findsNothing);
  });

  testWidgets('the status slot keeps its element when an agent starts', (
    tester,
  ) async {
    // Swapping widget types in this slot destroyed the element and restarted
    // the spinner from zero, which is the stutter under orchestration load.
    final state = _stackedWorkbenchState();
    final harness = await _pumpShell(tester, state: state);
    final before = tester.element(find.byKey(_statusGlyphKey).first);

    harness.agentStatus.setEntries(<String, AgentStatusEntry>{
      'tab-1': _agentStatusEntry(
        terminalSessionId: 'tab-1',
        workspaceId: 'workspace-1',
        tabId: 'tab-1',
        state: .working,
      ),
    });
    await tester.pump();

    expect(
      identical(tester.element(find.byKey(_statusGlyphKey).first), before),
      isTrue,
    );
  });

  testWidgets('working agents share a single spinner ticker', (tester) async {
    final state = _stackedWorkbenchState();
    await _pumpShell(
      tester,
      state: state,
      agentStatuses: <String, AgentStatusEntry>{
        'tab-1': _agentStatusEntry(
          terminalSessionId: 'tab-1',
          workspaceId: 'workspace-1',
          tabId: 'tab-1',
          state: .working,
        ),
        'tab-2': _agentStatusEntry(
          terminalSessionId: 'tab-2',
          workspaceId: 'workspace-2',
          tabId: 'tab-2',
          state: .working,
        ),
      },
    );

    expect(find.byType(AgentRunSharedSpinner), findsWidgets);
    // Other parts of Alera can legitimately show a Material progress
    // indicator. Workspace status glyphs must use the shared agent ticker.
    expect(
      find.descendant(
        of: find.byKey(_statusGlyphKey),
        matching: find.byType(CircularProgressIndicator),
      ),
      findsNothing,
    );
  });

  testWidgets('open Agent tabs stay in the sidebar without a status', (
    tester,
  ) async {
    final now = DateTime.utc(2026, 5, 22);
    WorkspaceTabRecord tab(String id, String title, [String? agentType]) =>
        WorkspaceTabRecord(
          id: id,
          workspaceId: 'workspace-1',
          title: title,
          createdAt: now,
          updatedAt: now,
          payload: {'agentType': ?agentType, 'manualTitle': agentType != null},
        );
    final harness = await _pumpShell(
      tester,
      state: _stackedWorkbenchState().copyWith(
        tabsByWorkspace: {
          'workspace-1': [
            tab('tab-1', 'Fix Login', 'codex'),
            tab('tab-2', 'Terminal 2'),
            tab('tab-3', 'Claude Code', 'claude'),
          ],
        },
        viewPrefs: WorkbenchViewPrefs.defaults.copyWith(
          expandedWorkspaceIds: {'workspace-1'},
        ),
      ),
    );
    final strip = find.byType(WorkspaceAgentIconStrip);
    final sidebar = find.byType(ProjectWorkbenchSidebar);
    Finder icon(String id) =>
        find.descendant(of: strip, matching: find.byKey(ValueKey(id)));
    Finder glyphs() => find.descendant(
      of: sidebar,
      matching: find.byType(WorkspaceAgentGroupGlyph),
    );

    expect(icon('tab-1'), findsOneWidget);
    expect(icon('tab-2'), findsNothing);
    expect(icon('tab-3'), findsOneWidget);
    expect(glyphs(), findsNothing);
    expect(
      find.descendant(of: sidebar, matching: find.text('Fix Login')),
      findsOneWidget,
    );
    expect(find.byTooltip('Codex\n\nFix Login'), findsWidgets);

    await tester.tap(icon('tab-1'));
    await _pumpShellTransitions(tester);
    expect(
      harness.controller.state.activeTabIdByWorkspace['workspace-1'],
      'tab-1',
    );

    final before = tester.element(icon('tab-1'));
    harness.agentStatus.setEntries({
      'tab-1': _agentStatusEntry(
        terminalSessionId: 'tab-1',
        workspaceId: 'workspace-1',
        tabId: 'tab-1',
        state: .waiting,
      ),
    });
    await tester.pump();
    expect(tester.element(icon('tab-1')), same(before));
    expect(
      find.descendant(
        of: icon('tab-1'),
        matching: find.byType(WorkspaceAgentGroupGlyph),
      ),
      findsOneWidget,
    );

    harness.agentStatus.setEntries(const {});
    await tester.pump();
    expect(tester.element(icon('tab-1')), same(before));
    expect(glyphs(), findsNothing);

    await tester.tap(
      find
          .descendant(of: sidebar, matching: find.byTooltip('Close Terminal'))
          .first,
    );
    await _pumpShellTransitions(tester);
    expect(icon('tab-1'), findsNothing);
    expect(icon('tab-3'), findsOneWidget);
  });
}

String _firstWorkspaceId(WorkbenchState state) {
  return state.workspacesByProject.values.first.first.id;
}
