import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_context.dart';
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
        MobileVerifiedAgentInterruptClient,
        MobileVerifiedAgentSteerClient,
        MobileObservedTabPinClient,
        MobileAgentContextClient {
  bool contextSupported = false;
  @override
  bool supportsVerifiedAgentSteer = false;
  @override
  bool supportsTabPin = false;
  bool steerAvailable = true;
  bool steerFailed = false;
  String activation = 'activation';
  final sentInstructions = <(String, String, String)>[];

  @override
  Future<void> steerObservedAgent(
    AgentPresenceSummary presence,
    String prompt,
  ) async {
    sentInstructions.add((
      presence.tabId,
      presence.contextOwner!.conversationId,
      prompt,
    ));
    steerAvailable = false;
    if (steerFailed) throw StateError('Acknowledgement lost');
  }

  @override
  Future<void> setObservedTabPinned(
    WorkspaceTabSummary tab,
    bool pinned,
  ) async {
    calls.add('pin ${tab.id} $pinned');
    tabs = [
      for (final existing in tabs)
        if (existing.id == tab.id)
          fakeTab(
            id: tab.id,
            title: tab.title,
            workspaceId: tab.workspaceId,
            pinned: pinned,
            updatedAtRevision: '2026-12-06T00:00:01Z',
          )
        else
          existing,
    ];
    emitEvent('workspaceTabsChanged');
  }

  bool contextReplaced = false;
  bool summarySaved = false;
  static const reportAt = '2026-12-04T01:00:00Z';

  @override
  bool get supportsAgentContext => contextSupported;

  @override
  Future<MobileAgentContextSnapshot> loadAgentContext(
    MobileAgentContextOwner owner,
  ) async {
    calls.add('context ${owner.conversationId}');
    return MobileAgentContextSnapshot(
      owner: contextReplaced
          ? const MobileAgentContextOwner(
              workspaceId: 'workspace-1',
              tabId: 'tab-1',
              sessionId: 'session-tab-1',
              conversationId: 'replacement',
            )
          : owner,
      overview: MobileAgentContextOverview(
        initialGoal: 'Original goal',
        currentFocus: 'New focus',
        progress: 'Raw report',
        overallSummary: summarySaved ? 'Saved overview' : null,
        timeline: const [
          MobileAgentContextMilestone(
            kind: 'report',
            text: 'Retained report',
            at: reportAt,
          ),
        ],
      ),
      summaryGuard: 'a' * 64,
      results: summarySaved
          ? const [
              MobileAgentSummaryResult(
                requestId: 'req',
                status: 'succeeded',
                message: 'Summary saved',
              ),
            ]
          : const [],
    );
  }

  @override
  Future<String> summarizeAgentContext(
    MobileAgentContextSnapshot snapshot, {
    required bool overall,
    String? reportAt,
  }) async {
    calls.add('summary ${snapshot.owner.conversationId} $overall $reportAt');
    summarySaved = true;
    return 'req';
  }

  String agentState = 'done';
  String revision = '2026-12-04T01:02:03.123456789Z';
  List<AgentPresenceSummary> extraAgents = const [];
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
      pinnedTerminalTabs: supportsTabPin
          ? {
              for (final tab in tabs)
                if (tab.isPinned && tab.isTerminal)
                  (
                    workspaceId: tab.workspaceId,
                    tabId: tab.id,
                    sessionId: tab.terminalSessionId,
                  ),
            }
          : null,
      agentPresence: [
        if (!closed)
          AgentPresenceSummary(
            terminalSessionId: 'session-tab-1',
            workspaceId: 'workspace-1',
            tabId: 'tab-1',
            agentType: 'codex',
            state: agentState,
            stateStartedAtRevision: revision,
            steerAvailable: supportsVerifiedAgentSteer && steerAvailable,
            contextOverview: contextSupported || supportsVerifiedAgentSteer
                ? MobileAgentContextOverview(
                    conversationId: activation,
                    goal: 'Original goal',
                    reportSummary: 'Latest compact report',
                    timeline: [
                      MobileAgentContextMilestone(
                        kind: 'report',
                        text: 'Original report text',
                        at: reportAt,
                        summary: 'Expanded timeline report',
                      ),
                    ],
                  )
                : null,
            prompt: 'Inspect runtime',
            toolName: 'read_file',
            toolInput: 'main.rs',
            lastAssistantMessage: 'Completed analysis',
          ),
        ...extraAgents,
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

Future<void> _mount(
  WidgetTester tester,
  _DashboardClient client, {
  bool animated = false,
  double textScale = 1,
}) async {
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: child!,
        ),
        home: const MobileAgentDashboardScreen(hostId: 'host-1'),
      ),
    ),
  );
  if (animated) {
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await tester.pump();
  } else {
    await tester.pumpAndSettle();
  }
}

void main() {
  testWidgets(
    '320dp dashboard keeps direct actions and context available with larger text',
    (tester) async {
      tester.view.physicalSize = const Size(320, 740);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = _DashboardClient()
        ..contextSupported = true
        ..supportsVerifiedAgentSteer = true
        ..supportsTabPin = true
        ..tabs = [
          fakeTab(
            id: 'tab-1',
            title: 'Codex',
            updatedAtRevision: '2026-12-06T00:00:00Z',
          ),
        ];
      await _mount(tester, client, textScale: 1.25);
      expect(find.text('Context').hitTestable(), findsOneWidget);
      expect(find.text('Steer').hitTestable(), findsOneWidget);
      expect(find.byTooltip('Pin Agent to top').hitTestable(), findsOneWidget);
      expect(
        tester.getSize(find.byTooltip('Pin Agent to top')).width,
        greaterThanOrEqualTo(48),
      );
      await tester.tap(find.text('Context'));
      await tester.pumpAndSettle();
      expect(find.text('Original goal'), findsOneWidget);
      expect(client.attachments, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'scoped Context summarizes only after confirmation and hides rebound conversation',
    (tester) async {
      final client = _DashboardClient()..contextSupported = true;
      await _mount(tester, client);
      await tester.tap(find.byTooltip('Agent actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('View Context'));
      await tester.pumpAndSettle();
      expect(find.text('Original goal'), findsOneWidget);
      expect(find.text('New focus'), findsOneWidget);
      expect(find.text('Recent milestones'), findsOneWidget);
      expect(find.text('Original excerpt'), findsNothing);
      expect(client.calls, contains('context activation'));
      await tester.ensureVisible(find.text('Generate overall summary'));
      await tester.tap(find.text('Generate overall summary'));
      await tester.pumpAndSettle();
      expect(
        client.calls.where((call) => call.startsWith('summary ')),
        isEmpty,
      );
      await tester.tap(find.text('Generate'));
      await tester.pumpAndSettle();
      expect(client.calls.where((call) => call.startsWith('summary ')), [
        'summary activation true null',
      ]);
      expect(find.text('Summary saved.'), findsOneWidget);
      expect(find.text('Saved overview'), findsOneWidget);
      client.contextReplaced = true;
      await tester.tap(find.byTooltip('Refresh Agent Context'));
      await tester.pumpAndSettle();
      expect(
        find.text(
          'Could not confirm the selected Agent Context. Refresh or reopen the Agent.',
        ),
        findsOneWidget,
      );
      expect(find.text('Original goal'), findsNothing);
      expect(find.text('Saved overview'), findsNothing);
      expect(find.text('Regenerate overall summary'), findsNothing);
    },
  );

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

  testWidgets(
    'review queue includes hidden waiting agents and card restore never stops a terminal',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = _DashboardClient()
        ..agentState = 'waiting'
        ..extraAgents = [
          const AgentPresenceSummary(
            terminalSessionId: 'session-tab-2',
            workspaceId: 'workspace-1',
            tabId: 'tab-2',
            agentType: 'claude',
            state: 'working',
            prompt: 'Other work',
          ),
        ];
      await _mount(tester, client, animated: true);
      Future<void> advance() async {
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        await tester.pump();
      }

      Finder card(String goal) =>
          find.ancestor(of: find.text(goal), matching: find.byType(Card));
      Future<void> menu(String goal, String action) async {
        await tester.tap(
          find.descendant(
            of: card(goal),
            matching: find.byTooltip('Agent actions'),
          ),
        );
        await advance();
        await tester.tap(find.text(action));
        await advance();
      }

      await menu('Inspect runtime', 'Hide card (keeps running)');
      expect(find.text('Inspect runtime'), findsNothing);
      expect(find.text('Other work'), findsOneWidget);
      expect(find.text('Needs You (1)'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('dashboard-needs-you')));
      await advance();
      expect(find.text('Inspect runtime'), findsOneWidget);
      expect(find.text('Other work'), findsNothing);
      await menu('Inspect runtime', 'Show card');
      expect(find.text('Hidden (1)'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('dashboard-needs-you')));
      await advance();
      expect(find.text('Other work'), findsOneWidget);
      await tester.tap(find.byTooltip('Status board'));
      await advance();
      expect(find.byKey(const ValueKey('agent-board-status')), findsOneWidget);
      expect(find.text('Inspect runtime'), findsOneWidget);
      expect(find.text('Other work'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('agent-board-status')));
      await advance();
      await tester.tap(find.text('Working · 1').last);
      await advance();
      expect(find.text('Other work'), findsOneWidget);
      expect(find.text('Inspect runtime'), findsNothing);
      await tester.tap(find.byTooltip('Grouped list'));
      await advance();
      await tester.tap(find.byTooltip('Collapse Working'));
      await advance();
      expect(find.text('Other work'), findsNothing);
      await tester.tap(find.byTooltip('Expand Working'));
      await advance();
      expect(find.text('Other work'), findsOneWidget);
      expect(client.closed, isFalse);
      expect(client.attachments, isEmpty);
      expect(
        client.calls.where(
          (call) =>
              call.startsWith('terminate-observed') ||
              call.startsWith('remove-observed') ||
              call.startsWith('interrupt-observed'),
        ),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'done cards expand summaries and mark only the observed completion read',
    (tester) async {
      final client = _DashboardClient()..contextSupported = true;
      await _mount(tester, client);
      expect(find.text('Unread'), findsOneWidget);
      expect(find.text('Latest compact report'), findsOneWidget);
      expect(find.text('Expanded timeline report'), findsNothing);
      await tester.tap(find.text('Details · Timeline (1)'));
      await tester.pumpAndSettle();
      expect(find.text('Expanded timeline report'), findsOneWidget);
      await tester.tap(find.text('Collapse details'));
      await tester.pumpAndSettle();
      expect(find.text('Expanded timeline report'), findsNothing);
      await tester.tap(find.byTooltip('Agent actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Mark as read'));
      await tester.pumpAndSettle();
      expect(find.text('Read'), findsOneWidget);
      expect(find.text('Unread'), findsNothing);
      await tester.tap(find.byTooltip('Agent actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Mark as unread'));
      await tester.pumpAndSettle();
      expect(find.text('Unread'), findsOneWidget);
      await tester.tap(find.byTooltip('Agent actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Mark as read'));
      await tester.pumpAndSettle();
      client.revision = '2026-12-04T01:02:03.123456790Z';
      await tester.tap(find.byTooltip('Refresh agents'));
      await tester.pumpAndSettle();
      expect(find.text('Unread'), findsOneWidget);
      expect(find.text('Read'), findsNothing);
      expect(client.attachments, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'direct Steer sends only after confirmation to the observed idle activation',
    (tester) async {
      final client = _DashboardClient()
        ..supportsVerifiedAgentSteer = true
        ..tabs = [fakeTab(id: 'tab-1', title: 'Codex')];
      await _mount(tester, client);
      await tester.tap(find.text('Steer'));
      await tester.pumpAndSettle();
      final send = find.widgetWithText(FilledButton, 'Send instruction');
      expect(tester.widget<FilledButton>(send).onPressed, isNull);
      await tester.enterText(
        find.byKey(const ValueKey('dashboard-steer-prompt')),
        'Fix the tests\nThen report',
      );
      await tester.pumpAndSettle();
      expect(client.sentInstructions, isEmpty);
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(client.sentInstructions, [
        ('tab-1', 'activation', 'Fix the tests\nThen report'),
      ]);
      expect(client.writes, isEmpty);
      expect(client.attachments, isEmpty);
      expect(
        tester
            .widget<TextButton>(find.widgetWithText(TextButton, 'Steer'))
            .onPressed,
        isNull,
      );
      expect(
        find.text('Host acknowledged instruction. Check the Agent status.'),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'Steer refuses a replaced conversation while dialog is open and does not retry lost acknowledgement',
    (tester) async {
      final client = _DashboardClient()
        ..supportsVerifiedAgentSteer = true
        ..tabs = [fakeTab(id: 'tab-1', title: 'Codex')];
      await _mount(tester, client);
      await tester.tap(find.text('Steer'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('dashboard-steer-prompt')),
        'Do work',
      );
      client.activation = 'replacement';
      client.emitEvent('agentPresenceChanged');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Send instruction'));
      await tester.pumpAndSettle();
      expect(client.sentInstructions, isEmpty);
      await tester.tap(find.text('Steer'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('dashboard-steer-prompt')),
        'Do other work',
      );
      client.steerFailed = true;
      await tester.pump();
      await tester.tap(find.text('Send instruction'));
      await tester.pumpAndSettle();
      expect(client.sentInstructions, [
        ('tab-1', 'replacement', 'Do other work'),
      ]);
      expect(
        find.text(
          'Instruction not confirmed. Inspect the Agent before sending again.',
        ),
        findsOneWidget,
      );
      expect(client.attachments, isEmpty);
      expect(client.writes, isEmpty);
    },
  );

  testWidgets(
    'shared pin updates Host metadata, reflects desktop unpin, and rejects stale pin',
    (tester) async {
      final client = _DashboardClient()
        ..supportsTabPin = true
        ..tabs = [
          fakeTab(
            id: 'tab-1',
            title: 'Codex',
            updatedAtRevision: '2026-12-06T00:00:00Z',
          ),
        ];
      await _mount(tester, client);
      await tester.tap(find.byTooltip('Pin Agent to top'));
      await tester.pumpAndSettle();
      expect(client.tabs.single.isPinned, isTrue);
      expect(client.calls, contains('pin tab-1 true'));
      expect(find.byTooltip('Unpin Agent'), findsOneWidget);
      client.tabs = [
        fakeTab(
          id: 'tab-1',
          title: 'Codex',
          updatedAtRevision: '2026-12-06T00:00:02Z',
        ),
      ];
      client.emitEvent('workspaceTabsChanged');
      await tester.pump(const Duration(milliseconds: 120));
      await tester.pumpAndSettle();
      expect(find.byTooltip('Pin Agent to top'), findsOneWidget);
      // Another desktop pin arrives before the phone has observed it.
      client.tabs = [
        fakeTab(
          id: 'tab-1',
          title: 'Codex',
          pinned: true,
          updatedAtRevision: '2026-12-06T00:00:03Z',
        ),
      ];
      await tester.tap(find.byTooltip('Pin Agent to top'));
      await tester.pumpAndSettle();
      expect(client.calls.where((call) => call.startsWith('pin ')), [
        'pin tab-1 true',
      ]);
      expect(find.byTooltip('Unpin Agent'), findsOneWidget);
      expect(client.attachments, isEmpty);
      expect(client.writes, isEmpty);
    },
  );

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
