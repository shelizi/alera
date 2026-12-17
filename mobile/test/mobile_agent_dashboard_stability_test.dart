import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_context.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_refresh_gate.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _StabilityClient extends FakeTerminalClient
    implements
        MobileVerifiedAgentSteerClient,
        MobileVerifiedAgentInterruptClient,
        MobileObservedTabPinClient {
  Completer<void>? sidebarGate;

  @override
  bool supportsVerifiedAgentSteer = true;
  @override
  bool supportsVerifiedAgentInterrupt = true;
  @override
  bool supportsTabPin = true;

  @override
  Future<void> steerObservedAgent(
    AgentPresenceSummary presence,
    String prompt,
  ) async {}

  @override
  Future<void> interruptObservedAgent(AgentPresenceSummary presence) async {}

  @override
  Future<void> setObservedTabPinned(dynamic tab, bool pinned) async {}

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async {
    await sidebarGate?.future;
    return WorkspaceSidebarSnapshot(
      projects: const [
        ProjectSummary(id: 'p1', name: 'Alera Mobile', repoPath: '/repo'),
      ],
      workspaces: const [
        WorkspaceSummary(
          id: 'w1',
          projectId: 'p1',
          name: 'cross-project-tabs-and-agent-stability',
          path: '/repo/wt',
        ),
      ],
      tags: const [],
      activity: const {},
      viewPrefs: const MobileViewPrefs(),
      confirmWorkspaceRemoval: true,
      pinnedTerminalTabs: const {},
      agentPresence: const [
        AgentPresenceSummary(
          terminalSessionId: 'session-1',
          workspaceId: 'w1',
          tabId: 'tab-1',
          agentType: 'codex',
          state: 'done',
          stateStartedAtRevision: '2026-12-17T00:00:00Z',
          steerAvailable: true,
          contextOverview: MobileAgentContextOverview(
            conversationId: 'conv-1',
            goal: 'Stabilize mobile agent dashboard loading',
            reportSummary: 'Removed refresh layout shifts',
            timeline: [
              MobileAgentContextMilestone(
                kind: 'report',
                text: 'Checked layout bounds',
                at: '2026-12-17T00:00:00Z',
              ),
            ],
          ),
        ),
      ],
    );
  }
}

void main() {
  testWidgets(
    'agent dashboard cards do not jump while terminal client resolves or snapshots refresh',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final client = _StabilityClient();
      addTearDown(client.dispose);
      final terminalReady = Completer<void>();

      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host-1').overrideWith((_) async => client),
            terminalClientProvider('host-1').overrideWith((_) async {
              await terminalReady.future;
              return client;
            }),
          ],
          child: MaterialApp(
            theme: buildAleraMobileDarkTheme(),
            home: const MobileAgentDashboardScreen(hostId: 'host-1'),
          ),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));

      // Frame 1: terminalClientProvider is still loading, yet Steer and Pin
      // are already rendered in their final layout slots.
      expect(find.text('Steer'), findsOneWidget);
      expect(find.byTooltip('Pin Agent to top'), findsOneWidget);
      final initialCardRect = tester.getRect(find.byType(Card));
      final initialPinRect = tester.getRect(find.byTooltip('Pin Agent to top'));
      final initialSteerRect = tester.getRect(find.text('Steer'));

      // Complete terminalClientProvider and verify zero geometry jump.
      terminalReady.complete();
      await tester.pumpAndSettle();
      expect(tester.getRect(find.byType(Card)), initialCardRect);
      expect(
        tester.getRect(find.byTooltip('Pin Agent to top')),
        initialPinRect,
      );
      expect(tester.getRect(find.text('Steer')), initialSteerRect);

      // Trigger a coalesced presence refresh and hold it mid-flight:
      // neither the overlay progress bar nor !verified may move the card,
      // remove the Pin icon, or remove the Steer button.
      final refreshGate = Completer<void>();
      client.sidebarGate = refreshGate;
      client.emitEvent('agentPresenceChanged');
      await tester.pump();
      await tester.pump(MobileListRefreshGate.interval);
      await tester.pump();

      expect(find.byType(LinearProgressIndicator), findsOneWidget);
      expect(find.byTooltip('Pin Agent to top'), findsOneWidget);
      expect(find.text('Steer'), findsOneWidget);
      expect(tester.getRect(find.byType(Card)), initialCardRect);
      expect(
        tester.getRect(find.byTooltip('Pin Agent to top')),
        initialPinRect,
      );
      expect(tester.getRect(find.text('Steer')), initialSteerRect);

      // Finish refresh and verify geometry remains identical.
      refreshGate.complete();
      client.sidebarGate = null;
      await tester.pumpAndSettle();
      expect(tester.getRect(find.byType(Card)), initialCardRect);
      expect(
        tester.getRect(find.byTooltip('Pin Agent to top')),
        initialPinRect,
      );
      expect(tester.getRect(find.text('Steer')), initialSteerRect);
      expect(tester.takeException(), isNull);
    },
  );
}
