import 'dart:async';

import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_keys_settings_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _PinClient extends FakeTerminalClient
    implements MobileObservedTabPinClient {
  @override
  bool supportsTabPin = true;

  @override
  Future<void> setObservedTabPinned(
    WorkspaceTabSummary tab,
    bool pinned,
  ) async {
    calls.add('pin ${tab.id} $pinned ${tab.updatedAtRevision}');
    final old = tabs.singleWhere((item) => item.id == tab.id);
    expect(old.updatedAtRevision, tab.updatedAtRevision);
    final payload = {...old.payload};
    if (pinned) {
      payload['pinned'] = true;
    } else {
      payload.remove('pinned');
    }
    final updated = WorkspaceTabSummary(
      id: old.id,
      workspaceId: old.workspaceId,
      kind: old.kind,
      title: old.title,
      payload: payload,
      runtimeTitle: old.runtimeTitle,
      updatedAtRevision: '2026-12-04T01:02:04.000Z',
    );
    // Emulate a host listing that moves the updated Tab to the front.
    tabs = [updated, ...tabs.where((item) => item.id != tab.id)];
  }
}

void main() {
  testWidgets('New terminal and legacy file search need only one tap', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final client = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..workspaceFiles = ['src/main.dart'];
    addTearDown(client.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('Source Control'), findsNothing);
    await tester.tap(find.byTooltip('New Terminal'));
    await tester.pumpAndSettle();
    expect(
      client.calls.where((call) => call.startsWith('create workspace-1 ')),
      hasLength(1),
    );
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'created-1',
    );

    await tester.tap(find.byTooltip('Browse Files'));
    await tester.pumpAndSettle();
    expect(find.byType(WorkspaceFilePickerSheet), findsOneWidget);
    expect(find.text('src/main.dart'), findsOneWidget);
    expect(client.calls, contains('startWorkspaceQuickOpen workspace-1'));
    Navigator.of(
      tester.element(find.byType(WorkspaceFilePickerSheet)),
    ).pop();
    await tester.pumpAndSettle();
    expect(client.stoppedQuickOpenSessions, hasLength(1));
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'created-1',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('shared pin updates order without changing the active terminal', (
    tester,
  ) async {
    const revision = '2026-12-04T01:02:03.123456789Z';
    final client = _PinClient()
      ..tabs = [
        fakeTab(id: 'tab-1', title: 'Active', updatedAtRevision: revision),
        fakeTab(id: 'tab-2', title: 'Other', updatedAtRevision: revision),
      ];
    addTearDown(client.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'tab-1',
    );
    await tester.longPress(find.text('Other'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Pin Tab'));
    await tester.pumpAndSettle();
    expect(client.calls, contains('pin tab-2 true $revision'));
    expect(find.byTooltip('Pinned Tab'), findsOneWidget);
    expect(
      tester.getCenter(find.text('Other')).dx,
      lessThan(tester.getCenter(find.text('Active')).dx),
    );
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'tab-1',
    );
    await tester.longPress(find.text('Other'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Unpin Tab'));
    await tester.pumpAndSettle();
    expect(client.calls, contains('pin tab-2 false 2026-12-04T01:02:04.000Z'));
    expect(find.byTooltip('Pinned Tab'), findsNothing);
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'tab-1',
    );
  });

  testWidgets('Shows automatic titles in the tab chip and tab dialogs', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[
        fakeTab(id: 'tab-1', title: 'Terminal 1', runtimeTitle: 'Initial Task'),
      ];
    addTearDown(client.dispose);

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Initial Task'), findsOneWidget);
    expect(tester.widget<InputChip>(find.byType(InputChip)).avatar, isNull);
    expect(
      find.descendant(
        of: find.byType(AppBar),
        matching: find.byTooltip('Terminal Quick Keys'),
      ),
      findsOneWidget,
    );

    expect(find.byTooltip('More Actions'), findsNothing);
    await tester.tap(find.byTooltip('Terminal Quick Keys'));
    await tester.pumpAndSettle();
    expect(find.byType(TerminalKeysSettingsScreen), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();

    client.emitTerminalTitle(
      workspaceId: 'workspace-1',
      tabId: 'tab-1',
      title: 'Updated Task',
    );
    await tester.pumpAndSettle();
    expect(find.text('Updated Task'), findsOneWidget);

    await tester.tap(find.byTooltip('Close Tab'));
    await tester.pumpAndSettle();
    expect(find.text('Updated Task'), findsNWidgets(2));
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();

    await tester.longPress(find.text('Updated Task'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Rename Tab'));
    await tester.pumpAndSettle();
    final field = tester.widget<TextField>(
      find.descendant(
        of: find.byType(AleraRenameDialog),
        matching: find.byType(TextField),
      ),
    );
    expect(field.controller?.text, 'Updated Task');
  });

  testWidgets('Keeps the tab body mounted while the host connection reloads', (
    tester,
  ) async {
    // Reconnecting used to swap the body for a spinner, which disposed the
    // tab's state along with any pick whose upload was still in flight.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    addTearDown(client.dispose);
    final reconnect = Completer<void>();
    var connections = 0;

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async {
            connections += 1;
            if (connections > 1) await reconnect.future;
            return client;
          }),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(TerminalTabView), findsOneWidget);

    ProviderScope.containerOf(tester.element(find.byType(WorkspaceTabsScreen)))
        .invalidate(terminalClientProvider('host-1'));
    await tester.pump();

    expect(find.byType(TerminalTabView), findsOneWidget);

    reconnect.complete();
    await tester.pumpAndSettle();
    expect(find.byType(TerminalTabView), findsOneWidget);
  });

  testWidgets('Renders a commit graph tab chip without a terminal body', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[
        fakeTab(id: 'tab-1', title: 'Terminal 1'),
        fakeTab(id: 'tab-2', title: 'Commit Graph', kind: 'gitHistory'),
      ];
    addTearDown(client.dispose);

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Commit Graph'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
