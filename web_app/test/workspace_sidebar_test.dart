import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_prefs.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_sidebar.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart';

void main() {
  late FixtureClient client;
  late ProviderContainer container;
  late List<(String, String?)> opened;

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Future<void> pump(
    WidgetTester tester, {
    MobileViewPrefs prefs = const .new(supportsManualOrder: true),
    List<ProjectSummary>? projects,
  }) async {
    opened = [];
    client = FixtureClient(
      snapshotOf(
        projects:
            projects ?? [project('alera'), project('notes', kind: 'folder')],
        workspaces: [
          if (projects == null) ...[
            workspace('main', main: true),
            workspace('parent'),
            workspace('child', parent: 'parent'),
            workspace('old', archived: true),
          ],
        ],
        agents: [
          if (projects == null) ...[
            agent('t1', 'child', tool: 'Bash'),
            agent('t2', 'child', state: 'waiting', type: 'codex'),
          ],
        ],
        prefs: prefs,
      ),
    );
    container = ProviderContainer(overrides: fixtureOverrides(client));
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          theme: buildAleraWebTheme(),
          home: Scaffold(
            body: Row(
              children: [
                SizedBox(
                  width: 300,
                  child: WorkspaceSidebar(
                    runtimeId: fixtureHost,
                    selectedId: 'main',
                    selectedTabId: null,
                    header: const Text('Host'),
                    onOpenLink: (_) {},
                    onChatOpened: () {},
                    onSelected: (id, {tabId}) => opened.add((id, tabId)),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> rightClick(WidgetTester tester, Finder finder) async {
    await tester.tap(finder, buttons: kSecondaryButton);
    await settle(tester);
  }

  MobileViewPrefs prefs() => container.read(sidebarPrefsProvider(fixtureHost));

  /// Takes the sidebar away at the end, which must stop its timers.
  void testSidebar(String name, Future<void> Function(WidgetTester) body) =>
      testWidgets(name, (tester) async {
        await body(tester);
        await tester.pumpWidget(
          UncontrolledProviderScope(
            container: container,
            child: const SizedBox.shrink(),
          ),
        );
        await tester.pump(const Duration(milliseconds: 100));
      });

  testSidebar('shows projects, workspaces and one icon per Agent', (
    tester,
  ) async {
    await pump(tester);
    expect(find.text('Projects'), findsOneWidget);
    // The order is by name, so there is nothing to drag.
    expect(find.byTooltip('Hold the handle for 0.5s to reorder'), findsNothing);
    for (final name in ['alera', 'notes', 'main', 'parent', 'child']) {
      expect(find.text(name), findsOneWidget);
    }
    expect(find.byType(AgentIdentityIcon), findsNWidgets(2));
    // Only a Git project can have more workspaces.
    expect(find.byTooltip('New Workspace in This Project'), findsOneWidget);
    expect(find.text('Bash'), findsNothing);
    await tester.tap(find.byTooltip('Show Agent Runs'));
    await settle(tester);
    expect(find.text('Bash'), findsOneWidget);
    await tester.tap(find.text('Bash'));
    expect(opened, [('child', 't1')]);
  });

  testSidebar('an archived workspace is restored by opening it', (
    tester,
  ) async {
    await pump(tester);
    expect(find.text('old'), findsNothing);
    await tester.tap(find.text('Archived'));
    await settle(tester);
    await tester.tap(find.text('old'));
    await settle(tester);
    expect(client.calls, ['restore old']);
    expect(opened, [('old', null)]);
  });

  testSidebar('a search marks the matches and Escape ends it', (tester) async {
    await pump(tester);
    await tester.enterText(find.byType(TextField), 'chi');
    await settle(tester);
    expect(find.text('main'), findsNothing);
    expect(find.text('child'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(find.text('main'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'nothing');
    await settle(tester);
    expect(find.text('No workspaces match "nothing"'), findsOneWidget);
  });

  testSidebar('the workspace menu follows the desktop', (tester) async {
    await pump(tester);
    await rightClick(tester, find.text('parent'));
    final labels = [
      for (final text in tester.widgetList<Text>(
        find.descendant(
          of: find.byWidgetPredicate((it) => it is PopupMenuItem),
          matching: find.byType(Text),
        ),
      ))
        text.data,
    ];
    expect(labels, [
      'Rename',
      'Pin Workspace',
      'Pin Workspace Tree',
      'Unpin Workspace Tree',
      'Manage Tags',
      'Set Parent Workspace',
      'Set Section',
      'Open in Browser',
      'Copy Path',
      'Sleep',
      'Archive',
      'Remove',
    ]);
    await tester.tap(find.text('Pin Workspace Tree'));
    await settle(tester);
    expect(client.calls, ['pin parent true', 'pin child true']);
  });

  testSidebar('Remove keeps the branch and what is not committed', (
    tester,
  ) async {
    await pump(tester);
    Future<void> remove() async {
      await rightClick(tester, find.text('child'));
      await tester.tap(find.text('Remove'));
      await settle(tester);
      expect(
        find.textContaining('files that Git ignores are permanently deleted'),
        findsOneWidget,
      );
      expect(
        find.textContaining('The branch feat/child is kept.'),
        findsOneWidget,
      );
      expect(
        find.textContaining('while it has uncommitted changes'),
        findsOneWidget,
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Remove'));
      await settle(tester);
    }

    client.clean = false;
    await remove();
    expect(find.textContaining('so it was not removed'), findsOneWidget);
    expect(client.calls, isEmpty);
    ScaffoldMessenger.of(tester.element(find.text('child')))
        .removeCurrentSnackBar();
    await settle(tester);

    // An Agent may write a file after that check.
    client
      ..clean = true
      ..refusal = 'Worktree has uncommitted or untracked files';
    await remove();
    expect(find.textContaining('uncommitted or untracked'), findsOneWidget);
    ScaffoldMessenger.of(tester.element(find.text('child')))
        .removeCurrentSnackBar();
    await settle(tester);

    client.refusal = null;
    await remove();
    expect(client.calls, ['remove child, branch too: false']);

    // The Host that has the rule is the one to decide.
    client
      ..clean = false
      ..runtimeCapabilities = const {'workspaceRemovalRequiresCleanV1'};
    await remove();
    expect(client.calls, hasLength(2));
  });

  testSidebar(
    'a branch is deleted when chosen, and asked about when not merged',
    (tester) async {
      await pump(tester);
      client.runtimeCapabilities = const {
        'workspaceRemovalRequiresCleanV1',
        'workspaceRemovalBranchChoiceV1',
      };
      Future<void> remove() async {
        await rightClick(tester, find.text('child'));
        await tester.tap(find.text('Remove'));
        await settle(tester);
        await tester.tap(find.byType(Checkbox));
        await settle(tester);
        await tester.tap(find.widgetWithText(FilledButton, 'Remove'));
        await settle(tester);
      }

      client.unmergedTip = 'tip';
      await remove();
      expect(find.textContaining('nor pushed: 2.'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await settle(tester);
      expect(client.calls, isEmpty);
      expect(find.byType(SnackBar), findsNothing);

      // Somebody commits while the question is open.
      await remove();
      client.unmergedTip = 'newer';
      await tester.tap(find.text('Remove with Branch'));
      await settle(tester);
      expect(client.calls, isEmpty);
      await tester.tap(find.text('Remove with Branch'));
      await settle(tester);
      expect(client.calls, ['remove child and its branch, confirmed newer']);

      client.refusal = 'Branch "main" is the default branch of the project and cannot be deleted. Keep it, then remove the worktree again.';
      await remove();
      expect(find.textContaining('is the default branch'), findsOneWidget);
      expect(client.calls, hasLength(1));
    },
  );

  testSidebar('an archived workspace is only removed by a Host that checks', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.text('Archived'));
    await settle(tester);
    Future<void> remove() async {
      await rightClick(tester, find.text('old'));
      await tester.tap(find.text('Remove'));
      await settle(tester);
      await tester.tap(find.widgetWithText(FilledButton, 'Remove'));
      await settle(tester);
    }

    await remove();
    expect(find.textContaining('Restore it before'), findsOneWidget);
    expect(client.calls, isEmpty);
    client.runtimeCapabilities = const {'workspaceRemovalRequiresCleanV1'};
    ScaffoldMessenger.of(tester.element(find.text('old')))
        .removeCurrentSnackBar();
    await settle(tester);
    await remove();
    expect(client.calls, ['remove old, branch too: false']);
  });

  testSidebar('Collapse All closes the projects', (tester) async {
    await pump(tester);
    await tester.tap(find.byTooltip('Collapse All'));
    await settle(tester);
    expect(find.text('main'), findsNothing);
    await tester.tap(find.byTooltip('Expand All'));
    await settle(tester);
    expect(find.text('child'), findsOneWidget);
    expect(find.text('Bash'), findsOneWidget);
  });

  testSidebar('View Options changes the list at once', (tester) async {
    await pump(tester);
    await tester.tap(find.byTooltip('View Options'));
    await settle(tester);
    await tester.tap(find.text('None'));
    await settle(tester);
    expect(prefs().groupBy, MobileWorkspaceGroupBy.none);
    expect(find.text('Workspaces'), findsOneWidget);
    await tester.tap(find.text('Show Agents As List'));
    await settle(tester);
    expect(
      container.read(workbenchLayoutControllerProvider).agentsAsList,
      isTrue,
    );
    expect(find.text('Bash'), findsOneWidget);
    expect(find.byTooltip('Show Agent Runs'), findsNothing);
  });

  testSidebar('projects are dragged by their handle in the manual order', (
    tester,
  ) async {
    const hint = 'Hold the handle for 0.5s to reorder';
    await pump(
      tester,
      prefs: const .new(supportsManualOrder: true, projectSort: .manual),
    );
    final handles = find.byTooltip(hint);
    expect(handles, findsNWidgets(2));
    final drag = await tester.startGesture(tester.getCenter(handles.last));
    await tester.pump(const Duration(milliseconds: 600));
    await drag.moveTo(tester.getCenter(find.text('alera')));
    await tester.pump();
    await drag.up();
    await settle(tester);
    expect(prefs().projectOrder, ['notes', 'alera']);
  });

  testSidebar('a Host without projects offers to add one', (tester) async {
    await pump(tester, projects: const []);
    expect(find.text('No projects yet'), findsOneWidget);
    expect(find.text('Add Your First Project'), findsOneWidget);
  });
}
