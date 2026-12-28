import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/mobile_pending_agent_opens.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

const workspaceA = WorkspaceSummary(
  id: 'a',
  projectId: 'p',
  name: 'Editor',
  branch: 'feat/editor',
  path: '/repo/editor',
);
const workspaceB = WorkspaceSummary(
  id: 'b',
  projectId: 'p',
  name: 'Runtime',
  branch: 'feat/runtime',
  path: '/repo/runtime',
);
const workspaceC = WorkspaceSummary(
  id: 'c',
  projectId: 'p2',
  name: 'API',
  branch: 'main',
  path: '/backend/api',
);

class _CatalogClient extends FakeTerminalClient
    implements MobileAgentTerminalClient, MobileObservedTabRemoval {
  List<ProjectSummary> projects = const [
    ProjectSummary(id: 'p', name: 'Alera', repoPath: '/repo'),
  ];
  List<WorkspaceSummary> workspaces = const [workspaceA, workspaceB];
  List<AgentPresenceSummary> presence = const [];
  @override
  bool supportsAgentTerminals = true;
  MobileAgentTerminalCatalog agentCatalog = const MobileAgentTerminalCatalog(
    installed: [
      MobileAgentTerminalChoice(
        id: 'claude',
        name: 'Claude Code',
        agentType: 'claude',
        kind: MobileAgentTerminalKind.installed,
      ),
      MobileAgentTerminalChoice(
        id: 'codex',
        name: 'Codex',
        agentType: 'codex',
        kind: MobileAgentTerminalKind.installed,
      ),
    ],
    profiles: [
      MobileAgentTerminalChoice(
        id: 'profile-review',
        name: 'Reviewer',
        agentType: 'claude',
        kind: MobileAgentTerminalKind.profile,
      ),
    ],
  );
  final openedAgents =
      <
        ({
          String workspaceId,
          MobileAgentTerminalChoice choice,
          String mutationId,
        })
      >[];
  final removedObservedTabIds = <String>[];
  int _nextAgentTab = 1;

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async =>
      WorkspaceSidebarSnapshot(
        projects: projects,
        workspaces: workspaces,
        tags: const [],
        activity: const {},
        viewPrefs: const MobileViewPrefs(),
        confirmWorkspaceRemoval: true,
        agentPresence: presence,
      );

  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async {
    calls.add('listTabs $workspaceId');
    return tabs.where((tab) => tab.workspaceId == workspaceId).toList();
  }

  @override
  Future<MobileAgentTerminalCatalog> listAgentTerminalChoices() async {
    calls.add('listAgentTerminalChoices');
    return agentCatalog;
  }

  @override
  Future<AgentProfileLaunchResult> openAgentTerminal({
    required String workspaceId,
    required MobileAgentTerminalChoice choice,
    required String clientMutationId,
  }) async {
    openedAgents.add((
      workspaceId: workspaceId,
      choice: choice,
      mutationId: clientMutationId,
    ));
    final tabId = 'agent-new-${_nextAgentTab++}';
    tabs = [
      ...tabs,
      fakeTab(id: tabId, title: choice.name, workspaceId: workspaceId),
    ];
    emitEvent('workspaceTabsChanged', payload: {'workspaceId': workspaceId});
    return AgentProfileLaunchResult(tabId: tabId, agentType: choice.agentType);
  }

  @override
  Future<void> removeObservedTab(WorkspaceTabSummary tab) async {
    removedObservedTabIds.add(tab.id);
    await removeTab(tab.id);
    emitEvent(
      'workspaceTabsChanged',
      payload: {'workspaceId': tab.workspaceId},
    );
  }
}

Future<void> _mountScreen(
  WidgetTester tester,
  _CatalogClient client,
  Widget child,
) async {
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
        mobilePendingAgentOpensProvider.overrideWithValue(
          MobilePendingAgentOpens(),
        ),
      ],
      child: MaterialApp(home: child),
    ),
  );
  await tester.pumpAndSettle();
  if (child is! MobileAgentDashboardScreen) return;
  expect(
    client.calls.where((call) => call.startsWith('listTabs')),
    isEmpty,
    reason: 'nothing is read before someone looks',
  );
  await tester.tap(find.byKey(const ValueKey('other-terminals')));
  await tester.pumpAndSettle();
}

Future<void> choose(WidgetTester tester, String tab, String action) async {
  await tester.tap(find.byKey(ValueKey('existing-tab-actions-$tab')));
  await tester.pumpAndSettle();
  await tester.tap(find.text(action));
  await tester.pumpAndSettle();
}

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
  });

  testWidgets(
    'catalog search is local and opening verifies the selected tab again',
    (tester) async {
      final client = _CatalogClient()
        ..tabs = [
          fakeTab(id: 'one', title: 'Editor changes', workspaceId: 'a'),
          fakeTab(id: 'two', title: 'Runtime optimization', workspaceId: 'b'),
        ];
      await _mountScreen(
        tester,
        client,
        const MobileAgentDashboardScreen(hostId: 'host-1'),
      );
      expect(find.text('Editor changes'), findsOneWidget);
      expect(find.text('Runtime optimization'), findsOneWidget);
      expect(
        client.calls.where((call) => call.startsWith('listTabs')).length,
        2,
      );
      expect(client.attachments, isEmpty);

      await tester.enterText(find.byType(TextField), 'runtime optimization');
      await tester.pumpAndSettle();
      expect(find.text('Editor changes'), findsNothing);
      expect(find.text('Runtime optimization'), findsOneWidget);
      expect(
        client.calls.where((call) => call.startsWith('listTabs')).length,
        2,
      );

      // A closed/moved/recreated target must not open a different terminal.
      client.tabs = [
        fakeTab(id: 'one', title: 'Editor changes', workspaceId: 'a'),
      ];
      await tester.tap(find.text('Runtime optimization'));
      await tester.pumpAndSettle();
      expect(
        find.text(
          'Could not open terminal. Check the host connection and retry.',
        ),
        findsOneWidget,
      );
      expect(client.attachments, isEmpty);
      expect(client.calls.where((call) => call == 'listTabs b').length, 2);
    },
  );

  testWidgets(
    'initial session mismatch never automatically attaches a replacement',
    (tester) async {
      final client = _CatalogClient()
        ..tabs = [fakeTab(id: 'one', title: 'Replacement', workspaceId: 'a')];
      await _mountScreen(
        tester,
        client,
        const WorkspaceTabsScreen(
          hostId: 'host-1',
          workspace: workspaceA,
          initialTabId: 'one',
          initialTerminalSessionId: 'previous-session',
          selectFallbackTab: false,
        ),
      );
      expect(client.attachments, isEmpty);
      expect(find.text('Replacement'), findsOneWidget);
    },
  );

  testWidgets('the menu confirms and closes a tab across projects', (
    tester,
  ) async {
    final client = _CatalogClient()
      ..tabs = [
        fakeTab(id: 'one', title: 'Editor changes', workspaceId: 'a'),
        fakeTab(id: 'two', title: 'Runtime optimization', workspaceId: 'b'),
      ];
    await _mountScreen(
      tester,
      client,
      const MobileAgentDashboardScreen(hostId: 'host-1'),
    );

    await choose(tester, 'one', 'Close Tab');
    expect(find.text('Close Tab'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(client.removedObservedTabIds, isEmpty);
    expect(find.text('Editor changes'), findsOneWidget);

    await choose(tester, 'one', 'Close Tab');
    await tester.tap(find.widgetWithText(FilledButton, 'Close'));
    await tester.pumpAndSettle();

    expect(client.calls, contains('terminate session-one'));
    expect(client.removedObservedTabIds, ['one']);
    expect(find.text('Editor changes'), findsNothing);
    expect(find.text('Runtime optimization'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'new agent dialog lets user choose project, worktree and agent type',
    (tester) async {
      final client = _CatalogClient()
        ..projects = const [
          ProjectSummary(id: 'p', name: 'Alera', repoPath: '/repo'),
          ProjectSummary(id: 'p2', name: 'Backend', repoPath: '/backend'),
        ]
        ..workspaces = const [workspaceA, workspaceB, workspaceC]
        ..tabs = [
          fakeTab(id: 'one', title: 'Editor changes', workspaceId: 'a'),
        ];
      await _mountScreen(
        tester,
        client,
        const MobileAgentDashboardScreen(hostId: 'host-1'),
      );

      await tester.tap(find.byTooltip('New Agent'));
      await tester.pumpAndSettle();
      expect(find.text('Start Agent with Prompt'), findsOneWidget);
      await tester.tap(find.text('Open Agent'));
      await tester.pumpAndSettle();
      expect(find.text('New Agent'), findsOneWidget);

      await tester.tap(
        find.byKey(const ValueKey('existing-tabs-agent-project')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Alera').last);
      await tester.pumpAndSettle();

      await tester.tap(
        find.byKey(const ValueKey('existing-tabs-agent-worktree')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Runtime (feat/runtime)'));
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const ValueKey('existing-tabs-agent-type')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Claude Code'));
      await tester.pumpAndSettle();

      await tester.tap(find.widgetWithText(FilledButton, 'Open Agent'));
      await tester.pumpAndSettle();

      expect(client.openedAgents, hasLength(1));
      expect(client.openedAgents.single.workspaceId, 'b');
      expect(client.openedAgents.single.choice.id, 'claude');
      expect(find.byType(WorkspaceTabsScreen), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'a plain terminal can get an Agent beside it, and an Agent is not listed twice',
    (tester) async {
      final client = _CatalogClient()
        ..presence = const [
          AgentPresenceSummary(
            terminalSessionId: 'session-two',
            workspaceId: 'b',
            tabId: 'two',
            agentType: 'claude',
            state: 'waiting',
          ),
        ]
        ..tabs = [
          fakeTab(id: 'one', title: 'Editor changes', workspaceId: 'a'),
          fakeTab(id: 'two', title: 'Nightly job', workspaceId: 'b'),
        ];
      await _mountScreen(
        tester,
        client,
        const MobileAgentDashboardScreen(hostId: 'host-1'),
      );
      expect(find.text('Other Terminals (1)'), findsOneWidget);
      expect(find.text('Nightly job'), findsNothing);

      await tester.enterText(find.byType(TextField), 'nightly');
      await tester.pumpAndSettle();
      expect(
        find.text('Nightly job'),
        findsOneWidget,
        reason: 'a search that only fits the tab still finds it',
      );
      await tester.enterText(find.byType(TextField), '');
      await tester.pumpAndSettle();

      await choose(tester, 'one', 'Open Agent in This Worktree');
      expect(find.text('Alera / Editor (feat/editor)'), findsOneWidget);
      await tester.tap(
        find.byKey(const ValueKey('worktree-agent-choice-installed-codex')),
      );
      await tester.pumpAndSettle();

      expect(client.openedAgents, hasLength(1));
      expect(client.openedAgents.single.workspaceId, 'a');
      expect(client.openedAgents.single.choice.id, 'codex');
      expect(find.byType(WorkspaceTabsScreen), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}
