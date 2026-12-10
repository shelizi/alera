import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_tab_close_plan.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';

const _revision = '2026-12-06T12:00:00Z';

WorkspaceTabSummary _tab(
  String id,
  String title, {
  String kind = 'terminal',
  bool pinned = false,
  String? revision = _revision,
  String workspace = 'workspace-1',
  Map<String, Object?> payload = const {},
}) => WorkspaceTabSummary(
  id: id,
  workspaceId: workspace,
  kind: kind,
  title: title,
  updatedAtRevision: revision,
  payload: {'terminalSessionId': 'session-$id', 'pinned': pinned, ...payload},
);

class _Host extends FakeTerminalClient implements MobileObservedTabRemoval {
  final removals = <String>[];
  Future<void>? closeGate;
  bool failNext = false;
  void Function()? afterRemove;
  @override
  Future<void> removeObservedTab(WorkspaceTabSummary tab) async {
    removals.add(tab.id);
    await closeGate;
    if (failNext) {
      failNext = false;
      throw TimeoutException('Unknown close receipt');
    }
    await removeTab(tab.id);
    afterRemove?.call();
    emitEvent('workspaceTabsChanged');
  }
}

Future<void> _mount(
  WidgetTester tester,
  FakeTerminalClient client, {
  String initial = 'anchor',
}) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetViewInsets);
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((_) async => client),
        workspaceClientProvider('host-1').overrideWith((_) async => client),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
      ],
      child: MaterialApp(
        theme: buildAleraMobileDarkTheme(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: WorkspaceTabsScreen(
          hostId: 'host-1',
          initialTabId: initial,
          workspace: const WorkspaceSummary(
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
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  expect(finder.hitTestable(), findsOneWidget);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Future<void> _actions(WidgetTester tester, String title) async {
  await _tap(tester, find.byTooltip('All workspace tabs'));
  await _tap(tester, find.byTooltip('Actions for $title'));
}

Finder get _search => find.widgetWithText(TextField, 'Find a tab');

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    SharedPreferences.setMockInitialValues({});
  });

  test('close plans preserve pins, drafts, transfers, desktop editors and invalid observations', () {
    final tabs = [
      _tab('pin', 'Pinned', pinned: true),
      _tab('left', 'Left'),
      _tab('anchor', 'Anchor'),
      _tab('draft', 'Draft'),
      _tab('moved', 'Moved', payload: {'lastTerminalTabTransfer': null}),
      _tab('editor', 'Editor', kind: 'editor'),
      _tab('automation', 'Automation', payload: {'automationOwned': true}),
      _tab('legacy', 'Legacy', revision: null),
      _tab('right', 'Right'),
      _tab('diff', 'Diff', kind: 'gitDiff'),
    ];
    MobileTabClosePlan? plan(
      MobileTabCloseScope scope,
      List<WorkspaceTabSummary> ordered,
    ) => planMobileTabClose(
      orderedTabs: ordered,
      anchorId: 'anchor',
      workspaceId: 'workspace-1',
      scope: scope,
      protectedIds: {'draft'},
    );
    final others = plan(MobileTabCloseScope.others, tabs)!;
    expect(others.targets.map((tab) => tab.id), ['left', 'right', 'diff']);
    expect(others.skipped, 6);
    final right = plan(MobileTabCloseScope.right, tabs)!;
    expect(right.targets.map((tab) => tab.id), ['right', 'diff']);
    expect(right.skipped, 5);
    expect(plan(MobileTabCloseScope.others, [...tabs, tabs.first]), isNull);
    expect(
      plan(MobileTabCloseScope.others, [
        ...tabs,
        _tab('foreign', 'Foreign', workspace: 'workspace-2'),
      ]),
      isNull,
    );
    expect(
      matchesMobileTabCloseObservation(
        tabs[8],
        _tab('right', 'Right', pinned: true),
      ),
      isFalse,
    );
    expect(
      matchesMobileTabCloseObservation(
        tabs[8],
        _tab('right', 'Right', revision: '2026-12-06T13:00:00Z'),
      ),
      isFalse,
    );
  });

  testWidgets(
    'workspace navigator filters live tabs and selects only one terminal attachment',
    (tester) async {
      final client = _Host()
        ..tabs = [
          _tab('anchor', 'Active Terminal'),
          _tab(
            'agent',
            'Long running Agent task',
            payload: {'agentType': 'codex'},
          ),
          _tab('pinned', 'Pinned terminal', pinned: true),
          _tab(
            'file',
            'Report',
            kind: 'editor',
            payload: {'filePath': 'src/report.dart'},
          ),
          _tab('pdf', 'Desktop document', kind: 'pdf'),
        ];
      await _mount(tester, client);
      final before = client.attachments.length;
      await _tap(tester, find.byTooltip('All workspace tabs'));
      expect(find.text('5 of 5 tabs'), findsOneWidget);
      expect(client.attachments, hasLength(before));
      await _tap(tester, find.widgetWithText(ChoiceChip, 'Pinned'));
      expect(
        find.byKey(const ValueKey('navigator-tab-pinned')),
        findsOneWidget,
      );
      expect(find.byKey(const ValueKey('navigator-tab-agent')), findsNothing);
      await _tap(tester, find.widgetWithText(ChoiceChip, 'Agents'));
      expect(find.byKey(const ValueKey('navigator-tab-agent')), findsOneWidget);
      expect(find.byKey(const ValueKey('navigator-tab-pinned')), findsNothing);
      await _tap(tester, find.widgetWithText(ChoiceChip, 'All'));
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      await tester.enterText(_search, 'report.dart');
      await tester.pumpAndSettle();
      expect(find.text('1 of 5 tabs'), findsOneWidget);
      expect(find.byKey(const ValueKey('navigator-tab-file')), findsOneWidget);
      await tester.enterText(_search, 'desktop document');
      await tester.pumpAndSettle();
      final desktop = tester.widget<ListTile>(
        find.byKey(const ValueKey('navigator-tab-pdf')),
      );
      expect(desktop.onTap, isNull);
      expect(find.textContaining('Desktop-only'), findsOneWidget);
      await tester.enterText(_search, 'codex');
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('navigator-tab-agent')).hitTestable(),
        findsOneWidget,
      );
      tester.view.resetViewInsets();
      await _tap(tester, find.byKey(const ValueKey('navigator-tab-agent')));
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'agent',
      );
      expect(client.attachments.map((entry) => entry.tabId), [
        'anchor',
        'agent',
      ]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'close others reviews exact names and keeps pin, local draft, transferred and editor tabs',
    (tester) async {
      final client = _Host()
        ..tabs = [
          _tab('anchor', 'Anchor'),
          _tab('draft', 'Draft terminal'),
          _tab('right', 'Right terminal'),
          _tab('pin', 'Pinned terminal', pinned: true),
          _tab(
            'moved',
            'Moved terminal',
            payload: {'lastTerminalTabTransfer': null},
          ),
          _tab('file', 'Editor file', kind: 'editor'),
          _tab('close2', 'Other terminal'),
        ];
      await _mount(tester, client, initial: 'draft');
      await tester.enterText(
        find.widgetWithText(TextField, 'Type a command'),
        'unsent',
      );
      await _actions(tester, 'Anchor');
      await _tap(tester, find.text('Close Others'));
      expect(find.text('Close other tabs?'), findsOneWidget);
      expect(find.text('Close 2 tabs'), findsOneWidget);
      expect(client.removals, isEmpty);
      await _tap(tester, find.text('Cancel'));
      expect(client.removals, isEmpty);
      await _actions(tester, 'Anchor');
      await _tap(tester, find.text('Close Others'));
      await _tap(tester, find.text('Close 2 tabs'));
      expect(client.removals, ['right', 'close2']);
      expect(client.tabs.map((tab) => tab.id), [
        'anchor',
        'draft',
        'pin',
        'moved',
        'file',
      ]);
      expect(
        client.calls.where((call) => call.startsWith('terminate ')),
        isEmpty,
      );
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'draft',
      );
      expect(
        tester
            .widget<TextField>(find.widgetWithText(TextField, 'Type a command'))
            .controller!
            .text,
        'unsent',
      );
      expect(find.text('Closed 2 tabs · 4 kept'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'right-side close rejects a pin change after review before any write',
    (tester) async {
      final client = _Host()
        ..tabs = [
          _tab('left', 'Left'),
          _tab('anchor', 'Anchor'),
          _tab('right', 'Right'),
        ];
      await _mount(tester, client);
      await _actions(tester, 'Anchor');
      await _tap(tester, find.text('Close Tabs to the Right'));
      expect(find.text('Close 1 tabs'), findsOneWidget);
      client.tabs = [
        client.tabs[0],
        client.tabs[1],
        _tab('right', 'Right', pinned: true),
      ];
      await _tap(tester, find.text('Close 1 tabs'));
      expect(client.removals, isEmpty);
      expect(find.textContaining('Closed 0 of 1.'), findsOneWidget);
      expect(client.tabs, hasLength(3));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('unconfirmed batch stops without retry or subsequent removal', (
    tester,
  ) async {
    final client = _Host()
      ..tabs = [
        _tab('anchor', 'Anchor'),
        _tab('first', 'First'),
        _tab('second', 'Second'),
      ];
    await _mount(tester, client);
    await _actions(tester, 'Anchor');
    await _tap(tester, find.text('Close Others'));
    client.failNext = true;
    await _tap(tester, find.text('Close 2 tabs'));
    expect(client.removals, ['first']);
    expect(client.tabs, hasLength(3));
    expect(find.textContaining('Last close unconfirmed'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'after confirmed first close a changed remaining target stops batch',
    (tester) async {
      final client = _Host()
        ..tabs = [
          _tab('anchor', 'Anchor'),
          _tab('first', 'First'),
          _tab('second', 'Second'),
        ];
      await _mount(tester, client);
      await _actions(tester, 'Anchor');
      await _tap(tester, find.text('Close Others'));
      client.afterRemove = () {
        client.tabs = [
          client.tabs.first,
          _tab('second', 'Second', pinned: true),
        ];
      };
      await _tap(tester, find.text('Close 2 tabs'));
      expect(client.removals, ['first']);
      expect(find.textContaining('Closed 1 of 2.'), findsOneWidget);
      expect(client.tabs.map((tab) => tab.id), ['anchor', 'second']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'legacy client still exposes individual actions without batch options',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [_tab('anchor', 'Anchor'), _tab('right', 'Right')];
      await _mount(tester, client);
      await _actions(tester, 'Anchor');
      expect(find.text('Close Tab'), findsOneWidget);
      expect(find.text('Close Others'), findsNothing);
      expect(find.text('Close Tabs to the Right'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );
}
