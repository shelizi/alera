import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tabs_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

const workspaceA = WorkspaceSummary(
  id: 'a',
  projectId: 'p',
  name: 'Editor',
  path: '/repo/editor',
);
const workspaceB = WorkspaceSummary(
  id: 'b',
  projectId: 'p',
  name: 'Runtime',
  path: '/repo/runtime',
);

class _CatalogClient extends FakeTerminalClient {
  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async =>
      const WorkspaceSidebarSnapshot(
        projects: [ProjectSummary(id: 'p', name: 'Alera', repoPath: '/repo')],
        workspaces: [workspaceA, workspaceB],
        tags: [],
        activity: {},
        viewPrefs: MobileViewPrefs(),
        confirmWorkspaceRemoval: true,
      );

  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async {
    calls.add('listTabs $workspaceId');
    return tabs.where((tab) => tab.workspaceId == workspaceId).toList();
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
      ],
      child: MaterialApp(home: child),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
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
        const MobileExistingTabsScreen(hostId: 'host-1'),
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
      expect(find.textContaining('Could not open terminal:'), findsOneWidget);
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
}
