import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _DashboardClient extends FakeTerminalClient
    implements
        MobileObservedTerminalTermination,
        MobileObservedTabRemoval,
        MobileVerifiedAgentInterruptClient {
  String agentState = 'done';
  @override
  bool supportsVerifiedAgentInterrupt = true;

  @override
  Future<void> interruptObservedAgent(AgentPresenceSummary presence) async {
    calls.add('interrupt-observed ${presence.tabId}');
    agentState = 'done';
  }

  bool closed = false;

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async {
    return WorkspaceSidebarSnapshot(
      projects: const [
        ProjectSummary(id: 'project-1', name: 'Alera', repoPath: '/repo'),
      ],
      workspaces: const [
        WorkspaceSummary(
          id: 'workspace-1',
          projectId: 'project-1',
          name: 'Main',
          path: '/repo',
        ),
      ],
      tags: const [],
      activity: const {},
      viewPrefs: const MobileViewPrefs(),
      confirmWorkspaceRemoval: true,
      agentPresence: [
        if (!closed)
          AgentPresenceSummary(
            terminalSessionId: 'session-tab-1',
            workspaceId: 'workspace-1',
            tabId: 'tab-1',
            agentType: 'codex',
            state: agentState,
            stateStartedAtRevision: '2026-12-04T01:02:03.123456789Z',
            prompt: 'Inspect runtime',
            toolName: 'read_file',
            toolInput: 'main.rs',
            lastAssistantMessage: 'Completed analysis',
          ),
      ],
    );
  }

  @override
  Future<void> terminateObservedTerminal(WorkspaceTabSummary tab) async {
    calls.add('terminate-observed ${tab.id}');
  }

  @override
  Future<void> removeObservedTab(WorkspaceTabSummary tab) async {
    calls.add('remove-observed ${tab.id}');
    closed = true;
  }
}

Future<void> _mount(WidgetTester tester, _DashboardClient client) async {
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
      ],
      child: const MaterialApp(
        home: MobileAgentDashboardScreen(hostId: 'host-1'),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('interrupt confirms task only and preserves terminal', (
    tester,
  ) async {
    final client = _DashboardClient()
      ..agentState = 'waiting'
      ..tabs = [fakeTab(id: 'tab-1', title: 'Codex')];
    await _mount(tester, client);
    await tester.tap(find.byTooltip('Agent actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Interrupt Agent'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(
      client.calls.where((call) => call.startsWith('interrupt-observed')),
      isEmpty,
    );
    await tester.tap(find.text('Interrupt'));
    await tester.pumpAndSettle();
    expect(
      client.calls.where((call) => call.startsWith('interrupt-observed')),
      ['interrupt-observed tab-1'],
    );
    expect(client.closed, isFalse);
    expect(
      client.calls.where(
        (call) =>
            call.startsWith('terminate-observed') ||
            call.startsWith('remove-observed'),
      ),
      isEmpty,
    );
    await tester.tap(find.byTooltip('Agent actions'));
    await tester.pumpAndSettle();
    expect(find.text('Interrupt Agent'), findsNothing);
  });

  testWidgets('Context details and confirmed close work from the dashboard', (
    tester,
  ) async {
    final client = _DashboardClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Codex')];
    await _mount(tester, client);
    await tester.tap(find.byTooltip('Agent actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('View Context'));
    await tester.pumpAndSettle();
    expect(find.text('Current tool'), findsOneWidget);
    expect(find.text('read_file'), findsOneWidget);
    expect(find.text('Completed analysis'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Agent actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Close Terminal'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(
      client.calls.where((c) => c.startsWith('terminate-observed')),
      isEmpty,
    );
    await tester.tap(find.text('Close Terminal'));
    await tester.pumpAndSettle();
    expect(
      client.calls,
      containsAllInOrder(['terminate-observed tab-1', 'remove-observed tab-1']),
    );
    expect(find.text('No running agents'), findsOneWidget);
  });

  testWidgets('New Agent dialog launches and retries the same request', (
    tester,
  ) async {
    final client = _DashboardClient()..launchFailuresRemaining = 1;
    await _mount(tester, client);
    await tester.tap(find.byTooltip('New Agent'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    final dialog = find.byType(AlertDialog);
    expect(
      find.descendant(of: dialog, matching: find.text('New Agent')),
      findsOneWidget,
    );
    await tester.enterText(
      find.descendant(of: dialog, matching: find.byType(TextField)),
      'Fix regressions',
    );
    await tester.pump();
    await tester.tap(find.text('Launch'));
    await tester.pumpAndSettle();
    expect(client.agentLaunchMutationIds, hasLength(1));
    expect(find.textContaining('Launch not yet confirmed'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await tester.pumpAndSettle();
    expect(client.agentLaunchMutationIds, hasLength(2));
    expect(
      client.agentLaunchMutationIds.first,
      client.agentLaunchMutationIds.last,
    );
    expect(find.textContaining('Launch not yet confirmed'), findsNothing);
  });
}
