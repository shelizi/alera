part of 'alera_shell_page_suite.dart';

void _registerAleraShellWorkbenchTests() {
  testWidgets('shell renders the terminal workbench for the active workspace', (
    tester,
  ) async {
    await _pumpShell(tester, state: _populatedWorkbenchState());

    expect(find.byTooltip('New Tab'), findsOneWidget);
    expect(find.text('New Terminal'), findsNothing);
    expect(
      find.byKey(const ValueKey<String>('fake-terminal-tab-1')),
      findsOneWidget,
    );
    expect(find.text('No workspace selected'), findsNothing);
    expect(
      find.byWidgetPredicate(
        (widget) => widget.runtimeType.toString() == 'WorkbenchStatusBar',
      ),
      findsNothing,
    );
    expect(find.text('/repo/alera'), findsNothing);
    expect(find.widgetWithText(OutlinedButton, 'Add Project'), findsOneWidget);
    expect(find.byTooltip('Settings'), findsOneWidget);
  });

  testWidgets('workspace and tab surfaces show agent status indicators', (
    tester,
  ) async {
    await _pumpShell(
      tester,
      state: _populatedWorkbenchState(),
      agentStatuses: <String, AgentStatusEntry>{
        'tab-1': _agentStatusEntry(
          terminalSessionId: 'tab-1',
          workspaceId: 'workspace-1',
          tabId: 'tab-1',
          state: .waiting,
        ),
      },
    );

    expect(
      find.byWidgetPredicate(
        (widget) =>
            widget is Tooltip && widget.message == 'Codex needs confirmation',
      ),
      findsOneWidget,
    );
    expect(
      find.byWidgetPredicate(
        (widget) => widget is Tooltip && widget.message == 'Needs Confirmation',
      ),
      findsWidgets,
    );
  });

  testWidgets('inactive tab reflects agent status changes without selection', (
    tester,
  ) async {
    final harness = await _pumpShell(tester, state: _stackedWorkbenchState());
    final inactiveTab = find.byKey(
      const ValueKey<String>('workspace-tab-chip:tab-1'),
    );

    expect(
      harness.controller.state.activeTabIdByWorkspace['workspace-1'],
      'tab-2',
    );
    expect(
      find.descendant(
        of: inactiveTab,
        matching: find.byWidgetPredicate(
          (widget) => widget is Tooltip && widget.message == 'Codex working',
        ),
      ),
      findsNothing,
    );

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
      harness.controller.state.activeTabIdByWorkspace['workspace-1'],
      'tab-2',
    );
    expect(
      find.descendant(
        of: inactiveTab,
        matching: find.byWidgetPredicate(
          (widget) => widget is Tooltip && widget.message == 'Codex working',
        ),
      ),
      findsOneWidget,
    );

    harness.agentStatus.setEntries(<String, AgentStatusEntry>{
      'tab-1': _agentStatusEntry(
        terminalSessionId: 'tab-1',
        workspaceId: 'workspace-1',
        tabId: 'tab-1',
        state: .done,
      ),
    });
    await tester.pump();

    expect(
      harness.controller.state.activeTabIdByWorkspace['workspace-1'],
      'tab-2',
    );
    expect(
      find.descendant(
        of: inactiveTab,
        matching: find.byWidgetPredicate(
          (widget) =>
              widget is Tooltip && widget.message == 'Codex done (unacked)',
        ),
      ),
      findsOneWidget,
    );
  });

  testWidgets('live agent attention updates only the changed tab dot', (
    tester,
  ) async {
    final state = _stackedWorkbenchState();
    AgentStatusEntry entry(
      String id,
      AgentStatusState status, {
      String? tool,
    }) => _agentStatusEntry(
      terminalSessionId: id,
      workspaceId: 'workspace-1',
      tabId: id,
      state: status,
      toolName: tool,
    );
    final active = entry('tab-2', .waiting);
    final harness = await _pumpShell(
      tester,
      state: state,
      agentStatuses: {
        'tab-1': entry('tab-1', .working, tool: 'Read'),
        'tab-2': active,
      },
    );
    await tester.pump(const Duration(milliseconds: 300));
    // The right context rail reduces the strip viewport at this test's
    // default window size. Drain the deferred overflow/reveal layout passes
    // before measuring Agent-driven rebuilds (the spinner never settles).
    await tester.pump();
    await tester.pump();
    final workbench = find.byType(WorkspaceWorkbenchView);
    final foreground = find.byKey(
      const ValueKey<String>('fake-terminal-tab-2'),
    );
    final first = find.byKey(
      const ValueKey<String>('workspace-tab-chip:tab-1'),
    );
    final second = find.byKey(
      const ValueKey<String>('workspace-tab-chip:tab-2'),
    );
    Finder dot(Finder chip, String label) => find.descendant(
      of: chip,
      matching: find.byWidgetPredicate(
        (w) => w is Tooltip && w.message == label,
      ),
    );
    final originalWorkbench = tester.widget(workbench);
    final originalForeground = tester.widget(foreground);
    final originalFirst = tester.widget(first);
    final originalSecond = tester.widget(second);
    final originalDot = tester.widget(dot(first, 'Codex working'));

    await tester.pump();
    expect(tester.widget(first), same(originalFirst));
    expect(tester.widget(second), same(originalSecond));

    harness.agentStatus.setEntries({
      'tab-1': entry('tab-1', .working, tool: 'Write'),
      'tab-2': active,
    });
    await tester.pump();
    expect(tester.widget(workbench), same(originalWorkbench));
    expect(tester.widget(foreground), same(originalForeground));
    expect(tester.widget(first), same(originalFirst));
    expect(tester.widget(second), same(originalSecond));
    expect(tester.widget(dot(first, 'Codex working')), same(originalDot));

    harness.agentStatus.setEntries({
      'tab-1': entry('tab-1', .done),
      'tab-2': active,
    });
    await tester.pump();
    expect(dot(first, 'Codex done (unacked)'), findsOneWidget);
    expect(tester.widget(workbench), same(originalWorkbench));
    expect(tester.widget(foreground), same(originalForeground));
    expect(tester.widget(second), same(originalSecond));

    // A completion on the currently visible tab is still marked read.
    harness.agentStatus.setEntries({
      'tab-1': entry('tab-1', .done),
      'tab-2': entry('tab-2', .done),
    });
    await tester.pump();
    await tester.pump();
    expect(dot(second, 'Codex done'), findsOneWidget);
    expect(dot(first, 'Codex done (unacked)'), findsOneWidget);
    expect(tester.widget(workbench), same(originalWorkbench));

    // The strip is narrow here and has scrolled to the active second tab.
    await tester.ensureVisible(first);
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: first, matching: find.text('Terminal 1')),
    );
    await tester.pump(kDoubleTapTimeout + const Duration(milliseconds: 1));
    await tester.pumpAndSettle();
    expect(
      harness.controller.state.activeTabIdByWorkspace['workspace-1'],
      'tab-1',
    );
    expect(dot(first, 'Codex done'), findsOneWidget);
  });

  testWidgets('shell renders split terminal panes for one workspace', (
    tester,
  ) async {
    await _pumpShell(tester, state: _splitWorkbenchState());

    expect(find.byTooltip('New Tab'), findsNWidgets(2));
    expect(
      find.byKey(const ValueKey<String>('fake-terminal-tab-1')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey<String>('fake-terminal-tab-2')),
      findsOneWidget,
    );
  });

  testWidgets('focused split panes promote their workbench group', (
    tester,
  ) async {
    final harness = await _pumpShell(tester, state: _splitWorkbenchState());
    final before = harness.controller.state.layoutFor('workspace-1')!;
    final paneFocus = tester.widget<Focus>(
      find
          .byWidgetPredicate(
            (widget) =>
                widget is Focus &&
                widget.onFocusChange != null &&
                widget.canRequestFocus == false &&
                widget.skipTraversal == true,
          )
          .first,
    );

    paneFocus.onFocusChange!(true);
    await tester.pump();

    expect(
      harness.controller.state.layoutFor('workspace-1')!.activeGroupId,
      isNot(before.activeGroupId),
    );
  });

  testWidgets('dragging a tab to a pane edge creates a directional split', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));

    final harness = await _pumpShell(tester, state: _stackedWorkbenchState());

    final tabs = find.byWidgetPredicate(
      (widget) =>
          widget is Draggable &&
          widget.key is ValueKey<String> &&
          (widget.key! as ValueKey<String>).value.startsWith(
            'workspace-tab-chip:',
          ),
    );
    expect(tabs, findsNWidgets(2));
    expect(find.byTooltip('New Tab'), findsOneWidget);

    final secondTabStart = tester.getTopLeft(tabs.at(1)) + const Offset(24, 20);
    final terminalRect = tester.getRect(
      find.byKey(const ValueKey<String>('fake-terminal-tab-2')),
    );
    final target = Offset(terminalRect.right - 48, terminalRect.center.dy);
    final gesture = await tester.startGesture(secondTabStart);
    await tester.pump();
    await gesture.moveBy(const Offset(0, 96));
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.moveTo(target);
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.up();
    await _pumpShellTransitions(tester);

    final layout = harness.controller.state.layoutFor('workspace-1')!;
    expect(layout.paneGroupIds, hasLength(2));
    expect(layout.root.axis, WorkbenchSplitAxis.horizontal);
    expect(find.byTooltip('New Tab'), findsNWidgets(2));
    expect(
      find.byKey(const ValueKey<String>('fake-terminal-tab-1')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey<String>('fake-terminal-tab-2')),
      findsOneWidget,
    );
  });

  testWidgets('tab context menu exposes split, close, and title actions', (
    tester,
  ) async {
    final harness = await _pumpShell(tester, state: _stackedWorkbenchState());

    final tabs = find.byWidgetPredicate(
      (widget) =>
          widget is Draggable &&
          widget.key is ValueKey<String> &&
          (widget.key! as ValueKey<String>).value.startsWith(
            'workspace-tab-chip:',
          ),
    );
    await tester.tapAt(
      tester.getCenter(tabs.first),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();

    expect(find.text('Split Up'), findsOneWidget);
    expect(find.text('Split Down'), findsOneWidget);
    expect(find.text('Split Left'), findsOneWidget);
    expect(find.text('Split Right'), findsOneWidget);
    expect(find.text('Close'), findsOneWidget);
    expect(find.text('Close Others'), findsOneWidget);
    expect(find.text('Close Tabs to the Right'), findsOneWidget);
    expect(find.text('Change Title'), findsOneWidget);

    await tester.tap(find.text('Close Tabs to the Right'));
    await tester.pumpAndSettle();

    expect(harness.runtime.closedTabIds, <String>['tab-2']);
    expect(
      harness.controller.state.tabsFor('workspace-1').map((tab) => tab.id),
      <String>['tab-1'],
    );
  });

  testWidgets('middle-click on a tab closes it like the close button', (
    tester,
  ) async {
    final harness = await _pumpShell(tester, state: _stackedWorkbenchState());

    final tabs = find.byWidgetPredicate(
      (widget) =>
          widget is Draggable &&
          widget.key is ValueKey<String> &&
          (widget.key! as ValueKey<String>).value.startsWith(
            'workspace-tab-chip:',
          ),
    );
    await tester.tapAt(
      tester.getCenter(tabs.first),
      buttons: kMiddleMouseButton,
    );
    await tester.pumpAndSettle();

    expect(harness.runtime.closedTabIds, <String>['tab-1']);
    expect(
      harness.controller.state.tabsFor('workspace-1').map((tab) => tab.id),
      <String>['tab-2'],
    );
  });

  testWidgets('shell shows the empty state when there are no projects', (
    tester,
  ) async {
    await _pumpShell(tester, state: const WorkbenchState(bootstrapped: true));

    expect(find.text('No projects yet'), findsAtLeastNWidgets(1));
    expect(
      find.widgetWithText(FilledButton, 'Add Your First Project'),
      findsOneWidget,
    );
  });

  testWidgets('shell shows the empty state when no workspace is selected', (
    tester,
  ) async {
    await _pumpShell(
      tester,
      state: _populatedWorkbenchState().copyWith(activeWorkspaceId: null),
    );

    expect(find.text('Welcome to Alera'), findsOneWidget);
    expect(find.text('Quick Start'), findsOneWidget);
    expect(find.text('Keyboard Shortcuts'), findsOneWidget);
    expect(find.text('Projects & Workspaces'), findsNothing);
    expect(find.byTooltip('New Tab'), findsNothing);
  });

  testWidgets('terminal exit closes its tab and activates the remaining tab', (
    tester,
  ) async {
    final harness = await _pumpShell(tester, state: _stackedWorkbenchState());

    harness.runtime.emitExit(workspaceId: 'workspace-1', tabId: 'tab-2');
    await tester.pumpAndSettle();

    expect(harness.runtime.closedTabIds, <String>['tab-2']);
    expect(
      harness.controller.state.tabsFor('workspace-1').map((tab) => tab.id),
      <String>['tab-1'],
    );
    expect(harness.controller.state.activeWorkspaceId, 'workspace-1');
    expect(harness.controller.state.activeWorkspaceTab?.id, 'tab-1');
    expect(
      find.byKey(const ValueKey<String>('fake-terminal-tab-2')),
      findsNothing,
    );
    expect(
      find.byKey(const ValueKey<String>('fake-terminal-tab-1')),
      findsOneWidget,
    );
  });

  testWidgets('terminal exit closes the last tab and deselects the workspace', (
    tester,
  ) async {
    final harness = await _pumpShell(tester, state: _populatedWorkbenchState());

    harness.runtime.emitExit(workspaceId: 'workspace-1', tabId: 'tab-1');
    await tester.pumpAndSettle();

    expect(harness.runtime.closedTabIds, <String>['tab-1']);
    expect(harness.controller.state.tabsFor('workspace-1'), isEmpty);
    expect(harness.controller.state.activeWorkspace, isNull);
    expect(find.text('Welcome to Alera'), findsOneWidget);
    expect(
      find.byKey(const ValueKey<String>('fake-terminal-tab-1')),
      findsNothing,
    );
  });

  testWidgets('terminal exit closes tabs even when no workspace is selected', (
    tester,
  ) async {
    final harness = await _pumpShell(
      tester,
      state: _populatedWorkbenchState().copyWith(activeWorkspaceId: null),
    );

    harness.runtime.emitExit(workspaceId: 'workspace-1', tabId: 'tab-1');
    await tester.pumpAndSettle();

    expect(harness.runtime.closedTabIds, <String>['tab-1']);
    expect(harness.controller.state.tabsFor('workspace-1'), isEmpty);
    expect(harness.controller.state.activeWorkspace, isNull);
    expect(find.text('Welcome to Alera'), findsOneWidget);
  });

  testWidgets('clicking new-terminal button focuses the new session', (
    tester,
  ) async {
    final harness = await _pumpShell(tester, state: _populatedWorkbenchState());

    await tester.tap(find.byTooltip('New Tab'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('New Terminal'));
    // First pump runs the await chain; the second pump runs the
    // post-frame callback that requestFocus() defers to.
    await tester.pump();
    await tester.pump();

    expect(harness.runtime.totalFocusRequests, 1);
  });

  testWidgets('new-tab agent entry opens and focuses an agent session', (
    tester,
  ) async {
    final harness = await _pumpShell(
      tester,
      state: _populatedWorkbenchState(),
      installedAgents: <AgentType>[.claude],
    );

    // The button captures the detected list at build time; let the resolved
    // provider rebuild it before the menu opens.
    await tester.pump();

    await tester.tap(find.byTooltip('New Tab'));
    await tester.pumpAndSettle();

    expect(find.text('New Terminal'), findsOneWidget);
    expect(find.text('Claude Code'), findsOneWidget);

    await tester.tap(find.text('Claude Code'));
    // First pump runs the await chain; the second pump runs the
    // post-frame callback that requestFocus() defers to.
    await tester.pump();
    await tester.pump();

    expect(harness.runtime.totalFocusRequests, 1);
    expect(harness.controller.state.tabsFor('workspace-1'), hasLength(2));
  });

  testWidgets(
    'Windows Devin opens in the embedded terminal without external launch',
    (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      try {
        final externalTerminal = _RecordingExternalTerminalLauncher();
        final harness = await _pumpShell(
          tester,
          state: _populatedWorkbenchState(),
          installedAgents: <AgentType>[.devin],
          externalTerminalLauncher: externalTerminal,
        );

        await tester.pump();
        await tester.tap(find.byTooltip('New Tab'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Devin'));
        await tester.pump();
        await tester.pump();

        expect(externalTerminal.requests, isEmpty);
        expect(harness.runtime.peekSession('tab-2')?.isRunning, isTrue);
        expect(harness.runtime.totalFocusRequests, 1);
        expect(
          find.byKey(const ValueKey<String>('fake-terminal-tab-2')),
          findsOneWidget,
        );
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    },
  );

  testWidgets(
    'Windows Devin opens externally only through the tab context menu',
    (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      try {
        final externalTerminal = _RecordingExternalTerminalLauncher(
          externalTerminalLaunchFailure(
            .unavailable,
            'No native terminal available.',
          ),
        );
        final harness = await _pumpShell(
          tester,
          state: _populatedWorkbenchState(),
          installedAgents: <AgentType>[.devin],
          externalTerminalLauncher: externalTerminal,
        );

        await tester.pump();
        await tester.tap(find.byTooltip('New Tab'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Devin'));
        await tester.pump();
        await tester.pump();

        expect(externalTerminal.requests, isEmpty);
        await tester.tapAt(
          tester.getCenter(
            find.byKey(const ValueKey<String>('workspace-tab-chip:tab-2')),
          ),
          buttons: kSecondaryMouseButton,
        );
        await tester.pumpAndSettle();
        await tester.tap(find.text('Open In External Terminal'));
        await tester.pump();

        expect(externalTerminal.requests, hasLength(1));
        expect(externalTerminal.requests.single.terminalSessionId, 'tab-2');
        expect(harness.runtime.peekSession('tab-2')?.isRunning, isTrue);
        expect(harness.runtime.totalFocusRequests, 1);
        expect(harness.controller.state.tabsFor('workspace-1'), hasLength(2));
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    },
  );

  // Every agent in the + menu must remain inside Alera on Windows. Devin has
  // its own focused regression tests above; guard the other adapters too.
  for (final agentType in AgentType.values.where(
    (type) => type != AgentType.devin,
  )) {
    testWidgets(
      'Windows ${agentDisplayName(agentType)} does not auto-open an external terminal',
      (tester) async {
        debugDefaultTargetPlatformOverride = TargetPlatform.windows;
        try {
          final externalTerminal = _RecordingExternalTerminalLauncher();
          final harness = await _pumpShell(
            tester,
            state: _populatedWorkbenchState(),
            installedAgents: <AgentType>[agentType],
            externalTerminalLauncher: externalTerminal,
          );

          await tester.pump();
          await tester.tap(find.byTooltip('New Tab'));
          await tester.pumpAndSettle();
          await tester.tap(find.text(agentDisplayName(agentType)));
          await tester.pump();
          await tester.pump();

          expect(externalTerminal.requests, isEmpty);
          expect(harness.controller.state.tabsFor('workspace-1'), hasLength(2));
          expect(
            harness.controller.state.tabsFor('workspace-1').last.kind,
            WorkspaceTabKind.terminal,
          );
          expect(harness.runtime.peekSession('tab-2')?.isRunning, isTrue);
          expect(harness.runtime.totalFocusRequests, 1);
          expect(
            find.byKey(const ValueKey<String>('fake-terminal-tab-2')),
            findsOneWidget,
          );
        } finally {
          debugDefaultTargetPlatformOverride = null;
        }
      },
    );
  }

  testWidgets('new-terminal shortcut focuses the new session', (tester) async {
    final harness = await _pumpShell(tester, state: _populatedWorkbenchState());

    // Focus a descendant so key events bubble up to the global scope.
    await tester.tap(find.byType(TextField).first);
    await tester.pumpAndSettle();

    await tester.sendKeyDownEvent(.controlLeft);
    await tester.sendKeyDownEvent(.keyT);
    await tester.sendKeyUpEvent(.keyT);
    await tester.sendKeyUpEvent(.controlLeft);
    await tester.pumpAndSettle();

    expect(harness.runtime.totalFocusRequests, 1);
  });

  testWidgets('split shortcut focuses the new pane terminal', (tester) async {
    final harness = await _pumpShell(tester, state: _populatedWorkbenchState());

    await tester.tap(find.byType(TextField).first);
    await tester.pumpAndSettle();

    // Ctrl+Shift+D is the split-right default off macOS.
    await tester.sendKeyDownEvent(.controlLeft);
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyDownEvent(.keyD);
    await tester.sendKeyUpEvent(.keyD);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.sendKeyUpEvent(.controlLeft);
    await tester.pumpAndSettle();

    expect(harness.runtime.totalFocusRequests, 1);
  });

  testWidgets('workspace context menu shows supported workspace actions', (
    tester,
  ) async {
    final opener = WorkspaceFolderOpener(
      processRunner: _NoopProcessRunner(),
      platform: .macos,
      directoryExists: (_) async => true,
    );
    await _pumpShell(
      tester,
      state: _populatedWorkbenchState(),
      workspaceFolderOpener: opener,
    );

    await tester.tapAt(
      tester.getCenter(find.text('Main').first),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();

    expect(find.text('Rename'), findsOneWidget);
    expect(find.text('Manage Tags'), findsOneWidget);
    expect(find.text('Set Parent Workspace'), findsOneWidget);
    expect(find.text('Open in Finder'), findsOneWidget);
    expect(find.text('Open in Project Settings'), findsOneWidget);
    expect(find.text('Open Project Settings'), findsNothing);
    expect(find.text('Copy Path'), findsOneWidget);
    expect(find.text('Sleep'), findsOneWidget);
    expect(find.text('Remove'), findsOneWidget);

    await tester.tap(find.text('Remove'));
    await tester.pumpAndSettle();

    expect(find.text('Remove Workspace?'), findsNothing);
  });

  testWidgets('workspace context menu sleep confirms and closes every tab', (
    tester,
  ) async {
    final runtime = _FakeTerminalRuntime();
    final registry = EditorSessionRegistry();
    final files = _ShellWatcherFileService();
    addTearDown(registry.dispose);
    final initialState = _populatedWorkbenchState();
    final workspace = initialState.activeWorkspace!;
    final editorTab = WorkspaceTabRecord(
      id: 'editor-1',
      workspaceId: workspace.id,
      kind: .editor,
      title: 'Notes',
      createdAt: .utc(2026, 5, 22),
      updatedAt: .utc(2026, 5, 22),
      payload: const <String, Object?>{
        workspaceTabFilePathPayloadKey: 'notes.txt',
      },
    );
    registry.register(
      editorTab.id,
      EditorSessionHandle(
        isDirty: () => true,
        save: () async {},
        discard: () async {},
      ),
    );
    final harness = await _pumpShell(
      tester,
      state: initialState.copyWith(
        tabsByWorkspace: <String, List<WorkspaceTabRecord>>{
          ...initialState.tabsByWorkspace,
          workspace.id: <WorkspaceTabRecord>[
            ...initialState.tabsFor(workspace.id),
            editorTab,
          ],
        },
      ),
      terminalRuntime: runtime,
      editorSessionRegistry: registry,
      workspaceFiles: files,
      workspaceFolderOpener: WorkspaceFolderOpener(
        processRunner: _NoopProcessRunner(),
        platform: .macos,
        directoryExists: (_) async => true,
      ),
    );

    final editorWatchers = files.registered.entries
        .where((entry) => entry.value.contains(''))
        .map((entry) => entry.key)
        .toList();
    expect(editorWatchers, isNotEmpty);
    expect(files.stopped, isNot(containsAll(editorWatchers)));
    await tester.tapAt(
      tester.getCenter(find.text('Main').first),
      buttons: kSecondaryMouseButton,
    );
    await _pumpShellTransitions(tester);
    await tester.tap(find.text('Sleep'));
    await _pumpShellTransitions(tester);

    expect(find.text('Sleep Workspace?'), findsOneWidget);
    expect(
      find.textContaining(
        'One editor has unsaved changes that will be discarded.',
      ),
      findsOneWidget,
    );
    expect(runtime.closedWorkspaceIds, isEmpty);
    expect(find.text('Terminal 1'), findsAtLeastNWidgets(1));

    await tester.tap(find.widgetWithText(FilledButton, 'Sleep'));
    await _pumpShellTransitions(tester);

    expect(runtime.closedWorkspaceIds, <String>['workspace-1']);
    expect(harness.controller.state.tabsFor(workspace.id), isEmpty);
    expect(harness.controller.state.activeWorkspaceId, isNull);
    expect(
      find.byType(WorkspaceWorkbenchView, skipOffstage: false),
      findsNothing,
    );
    expect(files.cancelled, containsAll(editorWatchers));
    expect(files.stopped, containsAll(editorWatchers));
    expect(find.text('Terminal 1'), findsNothing);
    // The main checkout stays in the list without a terminal.
    expect(find.text('Not Active'), findsNothing);
    expect(find.text('Main'), findsAtLeastNWidgets(1));
  });

  testWidgets('collapsed rail can reopen the sidebar from a project avatar', (
    tester,
  ) async {
    final harness = await _pumpShell(tester, state: _populatedWorkbenchState());

    await tester.tap(find.byTooltip('Collapse Sidebar'));
    await _pumpShellTransitions(tester);

    expect(harness.controller.state.collapsed, isTrue);
    expect(find.byTooltip('Expand Sidebar'), findsOneWidget);

    await tester.tap(find.text('A'));
    await _pumpShellTransitions(tester);

    expect(harness.controller.state.collapsed, isFalse);
    expect(find.byTooltip('Collapse Sidebar'), findsOneWidget);
  });

  testWidgets('the icon rail keeps its place when the list is collapsed', (
    tester,
  ) async {
    await _pumpShell(tester, state: _populatedWorkbenchState());
    final entries = [
      for (final name in [
        'Workspace',
        'Group Chat',
        'Global Agents',
        'Automations',
        'Command Palette',
        'Settings',
      ])
        // The pinned tab of the group chat has the same name.
        find.byTooltip(name).first,
    ];
    final before = [for (final entry in entries) tester.getCenter(entry)];

    await tester.tap(find.byTooltip('Collapse Sidebar'));
    await _pumpShellTransitions(tester);
    expect([for (final entry in entries) tester.getCenter(entry)], before);

    await tester.tap(find.byTooltip('Command Palette'));
    await _pumpShellTransitions(tester);
    expect(find.text('Search commands'), findsOneWidget);
  });

  testWidgets('the active session of the sidebar shows itself over the chat', (
    tester,
  ) async {
    await _pumpShell(tester, state: _populatedWorkbenchState());
    final chats = ProviderScope.containerOf(
      tester.element(find.byType(AleraShellPage)),
    );
    bool covered() => chats.read(managementBotTabsProvider).visible;
    await tester.tap(find.text('Main').first);
    await _pumpShellTransitions(tester);
    for (final id in [
      ManagementBotTab.roomId,
      'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee',
    ]) {
      chats.read(managementBotTabsProvider.notifier).open(id);
      await _pumpShellTransitions(tester);
      expect(covered(), isTrue);
      await tester.tap(find.text('Main').first);
      await _pumpShellTransitions(tester);
      expect(covered(), isFalse);
    }
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('the group chat is pinned in the upper left pane only', (
    tester,
  ) async {
    tester.view
      ..physicalSize = const Size(1600, 900)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await _pumpShell(tester, state: _splitWorkbenchState());
    final chats = ProviderScope.containerOf(
      tester.element(find.byType(AleraShellPage)),
    );
    ManagementBotTabsState state() => chats.read(managementBotTabsProvider);
    final pinned = find.byKey(const Key('management-chat-tab'));
    final page = find.byType(ManagementBotChatPage);
    expect(pinned, findsOneWidget);
    // Alera starts with what was open.
    expect(state().visible, isFalse);
    final place = tester.getCenter(pinned);
    Finder terminal(int tab, {bool skipOffstage = true}) => find.byKey(
      ValueKey<String>('fake-terminal-tab-$tab'),
      skipOffstage: skipOffstage,
    );
    expect(terminal(1), findsOneWidget);
    expect(terminal(2), findsOneWidget);

    await tester.tap(pinned);
    await _pumpShellTransitions(tester);
    expect(page, findsOneWidget);
    // Both panes are covered, and the tabs stay in reach.
    for (final tab in [1, 2]) {
      expect(terminal(tab), findsNothing);
      expect(terminal(tab, skipOffstage: false), findsOneWidget);
    }
    expect(tester.getCenter(pinned), place);
    expect(
      tester.getTopLeft(page).dy,
      greaterThan(tester.getBottomLeft(pinned).dy),
    );

    // The tab that is active in its pane leads back.
    await tester.tap(find.text('Terminal 2'));
    await _pumpShellTransitions(tester);
    expect(state().visible, isFalse);
    expect(page, findsNothing);
    expect(terminal(1), findsOneWidget);
    expect(terminal(2), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('the group chat is there without any project', (tester) async {
    await _pumpShell(tester, state: const WorkbenchState(bootstrapped: true));
    await tester.tap(find.byKey(const Key('management-chat-tab')));
    await _pumpShellTransitions(tester);
    expect(find.byType(ManagementBotChatPage), findsOneWidget);
    expect(find.byKey(const Key('management-chat-tab')), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('sidebar search shows the empty-results state', (tester) async {
    await _pumpShell(tester, state: _populatedWorkbenchState());

    await tester.enterText(find.byType(TextField).first, 'missing');
    await tester.pumpAndSettle();

    expect(find.text('No workspaces match "missing"'), findsOneWidget);

    await tester.enterText(find.byType(TextField).first, '');
    await tester.pumpAndSettle();

    expect(find.text('Main'), findsAtLeastNWidgets(1));
  });

  testWidgets('settings button opens the settings dialog', (tester) async {
    await _pumpShell(tester, state: _populatedWorkbenchState());

    await tester.tap(find.byTooltip('Settings'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));

    expect(find.text('Application'), findsWidgets);
  });

  testWidgets('footer add-project button opens the add-project dialog', (
    tester,
  ) async {
    await _pumpShell(tester, state: _populatedWorkbenchState());

    await tester.tap(find.widgetWithText(OutlinedButton, 'Add Project'));
    await tester.pumpAndSettle();

    expect(find.widgetWithText(TextField, 'Project Path'), findsOneWidget);
  });
}
