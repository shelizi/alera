import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_snapshot_decoder.dart';
import 'package:alera_mobile/src/features/terminal/presentation/cross_project_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';

const _projectA = ProjectSummary(id: 'proj-a', name: 'Alpha', repoPath: '/a');
const _projectB = ProjectSummary(id: 'proj-b', name: 'Beta', repoPath: '/b');
const _projectC = ProjectSummary(id: 'proj-c', name: 'Gamma', repoPath: '/c');

const _workspaceA = WorkspaceSummary(
  id: 'ws-a',
  projectId: 'proj-a',
  name: 'Main',
  path: '/a',
);
const _workspaceB = WorkspaceSummary(
  id: 'ws-b',
  projectId: 'proj-b',
  name: 'API',
  path: '/b/api',
);
const _workspaceC = WorkspaceSummary(
  id: 'ws-c',
  projectId: 'proj-c',
  name: 'Web',
  path: '/c/web',
);

class _CrossProjectClient extends FakeTerminalClient {
  Completer<void>? sidebarGate;

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async {
    await sidebarGate?.future;
    return WorkspaceSidebarSnapshot(
      projects: const [_projectA, _projectB, _projectC],
      workspaces: const [_workspaceA, _workspaceB, _workspaceC],
      tags: const [],
      activity: const {},
      viewPrefs: const MobileViewPrefs(),
      confirmWorkspaceRemoval: true,
      terminalTabCountByWorkspaceId: {
        for (final ws in const [_workspaceA, _workspaceB, _workspaceC])
          ws.id: tabs.where((tab) => tab.workspaceId == ws.id).length,
      },
    );
  }

  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async {
    calls.add('listTabs $workspaceId');
    return tabs.where((tab) => tab.workspaceId == workspaceId).toList();
  }
}

Future<void> _mount(WidgetTester tester, _CrossProjectClient client) async {
  tester.view.physicalSize = const Size(480, 760);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
        terminalSnapshotDecoderProvider.overrideWithValue(
          (bytes, end) async => decodeTerminalSnapshotPrefix(bytes, end),
        ),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
      ],
      child: MaterialApp(
        theme: buildAleraMobileDarkTheme(),
        home: const MobileAgentDashboardScreen(hostId: 'host-1'),
      ),
    ),
  );
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const ValueKey('other-terminals')));
  await tester.pumpAndSettle();
}

Terminal _visibleTerminal(WidgetTester tester) =>
    tester.widget<TerminalView>(find.byType(TerminalView)).terminal;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  testWidgets(
    'cross-project tab switching keeps live terminals warm without reloading',
    (tester) async {
      final client = _CrossProjectClient()
        ..attachmentSnapshot = ascii.encode('hello-alpha\r\n')
        ..attachmentSnapshotCols = 80
        ..attachmentSnapshotRows = 24
        ..tabs = [
          fakeTab(id: 'tab-a', title: 'Claude Alpha', workspaceId: 'ws-a'),
          fakeTab(id: 'tab-b', title: 'Codex Beta', workspaceId: 'ws-b'),
          fakeTab(id: 'tab-c', title: 'Shell Gamma', workspaceId: 'ws-c'),
        ];
      await _mount(tester, client);

      await tester.tap(find.text('Claude Alpha'));
      await tester.pumpAndSettle();
      expect(find.byType(CrossProjectTabsScreen), findsOneWidget);
      final alpha = _visibleTerminal(tester);
      expect(alpha.buffer.getText(), contains('hello-alpha'));
      expect(client.attachments.map((entry) => entry.tabId), ['tab-a']);

      final listTabCallsBeforeSwitch = client.calls
          .where((call) => call.startsWith('listTabs'))
          .length;

      Future<void> tapChip(String tabId) async {
        final chip = find.byKey(ValueKey('cross-project-tab-chip-$tabId'));
        await tester.ensureVisible(chip);
        await tester.pump();
        await tester.tap(chip);
      }

      // Switch across projects to Beta, then Gamma.
      client.attachmentSnapshot = ascii.encode('hello-beta\r\n');
      await tapChip('tab-b');
      await tester.pumpAndSettle();
      final beta = _visibleTerminal(tester);
      expect(beta, isNot(same(alpha)));
      expect(beta.buffer.getText(), contains('hello-beta'));

      // Live output arriving while Alpha is offstage updates its live parser.
      client.emitOutput('session-tab-a', ascii.encode('alpha-live-update\r\n'));
      await tester.pump(const Duration(milliseconds: 100));
      await tester.pumpAndSettle();

      client.attachmentSnapshot = ascii.encode('hello-gamma\r\n');
      await tapChip('tab-c');
      await tester.pumpAndSettle();
      final gamma = _visibleTerminal(tester);
      expect(gamma, isNot(same(beta)));
      expect(gamma.buffer.getText(), contains('hello-gamma'));

      expect(client.attachments.map((entry) => entry.tabId), [
        'tab-a',
        'tab-b',
        'tab-c',
      ]);
      expect(client.calls, isNot(contains('detach session-tab-a')));
      expect(client.calls, isNot(contains('detach session-tab-b')));

      // Block every new attach: switching back across all three projects must
      // reuse the live mounted views with zero attach or listTabs RPCs.
      final gate = Completer<void>();
      client.attachCompletion = gate.future;
      try {
        await tapChip('tab-a');
        await tester.pump(const Duration(milliseconds: 200));
        expect(_visibleTerminal(tester), same(alpha));
        expect(alpha.buffer.getText(), contains('alpha-live-update'));
        expect(find.text('Starting terminal'), findsNothing);

        await tapChip('tab-b');
        await tester.pump(const Duration(milliseconds: 200));
        expect(_visibleTerminal(tester), same(beta));

        await tapChip('tab-c');
        await tester.pump(const Duration(milliseconds: 200));
        expect(_visibleTerminal(tester), same(gamma));

        expect(client.attachments.length, 3);
        expect(
          client.calls.where((call) => call.startsWith('listTabs')).length,
          listTabCallsBeforeSwitch,
        );
      } finally {
        gate.complete();
        client.attachCompletion = null;
      }

      // Desktop reclaiming a hidden warm tab evicts it without leaving active.
      client.emitDriverChanged('session-tab-a', 'desktop');
      await tester.pumpAndSettle();
      expect(find.byType(CrossProjectTabsScreen), findsOneWidget);
      expect(_visibleTerminal(tester), same(gamma));
      expect(client.calls, contains('detach session-tab-a'));

      // Memory pressure releases remaining hidden warm tabs.
      tester.binding.handleMemoryPressure();
      await tester.pumpAndSettle();
      expect(client.calls, contains('detach session-tab-b'));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'returning to the Agents page refreshes in background without blocking taps',
    (tester) async {
      final client = _CrossProjectClient()
        ..attachmentSnapshot = ascii.encode('ready\r\n')
        ..attachmentSnapshotCols = 80
        ..attachmentSnapshotRows = 24
        ..tabs = [
          fakeTab(id: 'tab-a', title: 'Claude Alpha', workspaceId: 'ws-a'),
          fakeTab(id: 'tab-b', title: 'Codex Beta', workspaceId: 'ws-b'),
        ];
      await _mount(tester, client);

      await tester.tap(find.text('Claude Alpha'));
      await tester.pumpAndSettle();
      expect(find.byType(CrossProjectTabsScreen), findsOneWidget);

      // Hold the background sidebar refresh open while returning.
      final refreshGate = Completer<void>();
      client.sidebarGate = refreshGate;
      await tester.binding.handlePopRoute();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 350));

      expect(find.byType(MobileAgentDashboardScreen), findsOneWidget);
      // Tapping another project's tab works immediately while refreshing.
      await tester.tap(find.text('Codex Beta'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 350));
      expect(find.byType(CrossProjectTabsScreen), findsOneWidget);

      refreshGate.complete();
      client.sidebarGate = null;
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );
}
