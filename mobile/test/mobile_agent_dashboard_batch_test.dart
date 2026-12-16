import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard_batch.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

const _revision = '2026-12-06T01:02:03.123456789Z';
const _nextRevision = '2026-12-06T01:02:03.123456790Z';
const _projects = [
  ProjectSummary(id: 'p1', name: 'Alera', repoPath: '/a'),
  ProjectSummary(id: 'p2', name: 'Bridge', repoPath: '/b'),
];
const _workspaces = [
  WorkspaceSummary(
    id: 'w1',
    projectId: 'p1',
    name: 'Editor',
    path: '/a/editor',
  ),
  WorkspaceSummary(id: 'w2', projectId: 'p2', name: 'Queue', path: '/b/queue'),
];

AgentPresenceSummary _agent(
  String id,
  String workspace,
  String state, {
  String revision = _revision,
}) => AgentPresenceSummary(
  terminalSessionId: 'session-$id',
  workspaceId: workspace,
  tabId: id,
  agentType: 'codex',
  state: state,
  stateStartedAtRevision: revision,
  prompt: 'Goal $id',
);

List<MobileAgentDashboardEntry> _entries(List<AgentPresenceSummary> statuses) =>
    buildMobileAgentDashboard(
      projects: _projects,
      workspaces: _workspaces,
      presence: statuses,
    ).expand((group) => group.entries).toList();

class _Client extends FakeTerminalClient
    implements MobileVerifiedAgentInterruptClient {
  List<AgentPresenceSummary> statuses = [
    _agent('a', 'w1', 'working'),
    _agent('b', 'w2', 'working'),
  ];
  final interrupted = <String>[];
  bool fail = false;
  bool changeSecond = false;
  bool connection = true;
  Completer<void>? gate;
  @override
  bool supportsVerifiedAgentInterrupt = true;

  _Client() {
    tabs = [
      fakeTab(id: 'a', title: 'Agent A', workspaceId: 'w1'),
      fakeTab(id: 'b', title: 'Agent B', workspaceId: 'w2'),
    ];
  }

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async =>
      WorkspaceSidebarSnapshot(
        projects: _projects,
        workspaces: _workspaces,
        tags: const [],
        activity: const {},
        viewPrefs: const MobileViewPrefs(),
        confirmWorkspaceRemoval: true,
        agentPresence: List.of(statuses),
      );

  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async {
    calls.add('listTabs $workspaceId');
    return tabs.where((tab) => tab.workspaceId == workspaceId).toList();
  }

  @override
  Future<void> interruptObservedAgent(AgentPresenceSummary presence) async {
    interrupted.add(presence.tabId);
    await gate?.future;
    if (fail) throw TimeoutException('Lost receipt');
    statuses = [
      for (final status in statuses)
        if (status.tabId == presence.tabId)
          _agent(status.tabId, status.workspaceId, 'done')
        else if (changeSecond && status.tabId == 'b')
          _agent('b', 'w2', 'working', revision: _nextRevision)
        else
          status,
    ];
    emitEvent('agentPresenceChanged');
  }
}

Future<DashboardInterruptBatchReceipt> _interrupt(_Client client) =>
    interruptDashboardBatch(
      observed: _entries(client.statuses),
      workspaceClient: client,
      terminalClient: client,
      stillCurrent: () => client.connection,
    );

Future<void> _mount(
  WidgetTester tester,
  _Client client, [
  ValueNotifier<Locale>? language,
]) async {
  final locale = language ?? ValueNotifier<Locale>(const Locale('en'));
  if (language == null) addTearDown(locale.dispose);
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
      ],
      child: ValueListenableBuilder<Locale>(
        valueListenable: locale,
        builder: (_, value, _) => MaterialApp(
          locale: value,
          supportedLocales: mobileSupportedLocales,
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(1.25)),
            child: child!,
          ),
          home: const MobileAgentDashboardScreen(hostId: 'host-1'),
        ),
      ),
    ),
  );
  await _settle(tester);
}

// A working Agent has an intentional animation; do not wait for no frames.
Future<void> _settle(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
  await tester.pump();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await _settle(tester);
  expect(finder.hitTestable(), findsOneWidget);
  await tester.tap(finder);
  await _settle(tester);
}

void main() {
  test('completion batch skips a changed nanosecond epoch and hides only the acknowledged completion', () {
    final view = MobileAgentDashboardViewState();
    final old = _entries([
      _agent('a', 'w1', 'done'),
      _agent('b', 'w2', 'done'),
    ]);
    final current = _entries([
      _agent('a', 'w1', 'done'),
      _agent('b', 'w2', 'done', revision: _nextRevision),
    ]);
    expect(
      applyDashboardCompletionBatch(
        view: view,
        observed: old,
        current: current,
        action: DashboardCompletionAction.hide,
      ),
      1,
    );
    expect(view.isHidden(current.first), isTrue);
    expect(view.isUnread(current.first), isFalse);
    expect(view.isHidden(current.last), isFalse);
    expect(view.isUnread(current.last), isTrue);
    final next = _entries([
      _agent('a', 'w1', 'done', revision: _nextRevision),
      _agent('b', 'w2', 'done', revision: _nextRevision),
    ]);
    view.reconcile(next);
    expect(view.hiddenCount, 0);
    expect(view.isUnread(next.first), isTrue);
    expect(
      applyDashboardCompletionBatch(
        view: view,
        observed: next,
        current: next,
        action: DashboardCompletionAction.hide,
      ),
      2,
    );
    expect(
      applyDashboardCompletionBatch(
        view: view,
        observed: next,
        current: next,
        action: DashboardCompletionAction.unread,
      ),
      2,
    );
    expect(
      applyDashboardCompletionBatch(
        view: view,
        observed: next,
        current: next,
        action: DashboardCompletionAction.show,
      ),
      2,
    );
    expect(view.hiddenCount, 0);
    expect(next.every(view.isUnread), isTrue);
  });

  test('interrupt batch verifies both workspace identities without attaching or writing raw input', () async {
    final client = _Client();
    addTearDown(client.dispose);
    final receipt = await _interrupt(client);
    expect(receipt.complete, isTrue);
    expect(receipt.confirmed, 2);
    expect(client.interrupted, ['a', 'b']);
    expect(client.calls, ['listTabs w1', 'listTabs w2']);
    expect(client.tabs, hasLength(2));
    expect(client.attachments, isEmpty);
    expect(client.writes, isEmpty);
  });

  test('batch stops after first receipt when next run epoch changes', () async {
    final client = _Client()..changeSecond = true;
    addTearDown(client.dispose);
    final receipt = await _interrupt(client);
    expect(receipt.confirmed, 1);
    expect(receipt.uncertain, isFalse);
    expect(client.interrupted, ['a']);
  });

  test(
    'uncertain interrupt never retries or proceeds to next target',
    () async {
      final client = _Client()..fail = true;
      addTearDown(client.dispose);
      final receipt = await _interrupt(client);
      expect(receipt.confirmed, 0);
      expect(receipt.uncertain, isTrue);
      expect(client.interrupted, ['a']);
      expect(client.tabs, hasLength(2));
    },
  );

  test('transferred tab, duplicate run, missing capability and connection change are rejected', () async {
    final client = _Client();
    addTearDown(client.dispose);
    client.tabs[0] = const WorkspaceTabSummary(
      id: 'a',
      workspaceId: 'w1',
      kind: 'terminal',
      title: 'Moved',
      payload: {
        'terminalSessionId': 'session-a',
        'lastTerminalTabTransfer': null,
      },
    );
    expect((await _interrupt(client)).confirmed, 0);
    client.tabs[0] = fakeTab(id: 'a', title: 'Agent A', workspaceId: 'w1');
    client.statuses.add(client.statuses.first);
    expect((await _interrupt(client)).confirmed, 0);
    client.statuses.removeLast();
    client.supportsVerifiedAgentInterrupt = false;
    expect((await _interrupt(client)).confirmed, 0);
    client.supportsVerifiedAgentInterrupt = true;
    client.connection = false;
    expect((await _interrupt(client)).confirmed, 0);
    expect(client.interrupted, isEmpty);
  });

  testWidgets(
    'cross-workspace completion selection retains filtered items and updates dashboard without writes',
    (tester) async {
      final client = _Client()
        ..statuses = [_agent('a', 'w1', 'done'), _agent('b', 'w2', 'done')];
      final language = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(language.dispose);
      await _mount(tester, client, language);
      await _tap(tester, find.byTooltip('Manage agents'));
      expect(find.text('2 eligible · 0 selected'), findsOneWidget);
      await _tap(tester, find.text('Select visible'));
      expect(find.text('2 eligible · 2 selected'), findsOneWidget);
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await _settle(tester);
      await tester.enterText(
        find.widgetWithText(TextField, 'Filter agents and workspaces'),
        'Bridge',
      );
      await _settle(tester);
      expect(find.text('1 eligible · 2 selected'), findsOneWidget);
      expect(find.text('1 outside filter'), findsOneWidget);
      expect(tester.takeException(), isNull);
      tester.view.resetViewInsets();
      language.value = const Locale('zh', 'TW');
      await _settle(tester);
      expect(find.text('符合 1 項 · 已選 2 項'), findsOneWidget);
      expect(find.text('篩選範圍外有 1 項'), findsOneWidget);
      language.value = const Locale('en');
      await _settle(tester);
      await _settle(tester);
      await _tap(tester, find.text('Read & hide'));
      expect(find.text('Updated 2 of 2 completions locally.'), findsOneWidget);
      await tester.binding.handlePopRoute();
      await _settle(tester);
      expect(find.text('Hidden (2)'), findsOneWidget);
      expect(find.text('Goal a'), findsNothing);
      expect(find.text('Goal b'), findsNothing);
      client.statuses = [
        _agent('a', 'w1', 'done', revision: _nextRevision),
        _agent('b', 'w2', 'done'),
      ];
      client.emitEvent('agentPresenceChanged');
      await _settle(tester);
      expect(find.text('Hidden (1)'), findsOneWidget);
      expect(find.text('Goal a'), findsOneWidget);
      expect(client.interrupted, isEmpty);
      expect(client.attachments, isEmpty);
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'active batch reviews exact targets, supports cancel, then shows acknowledged progress',
    (tester) async {
      final client = _Client();
      await _mount(tester, client);
      await _tap(tester, find.byTooltip('Manage agents'));
      await _tap(tester, find.text('Active tasks'));
      await _tap(tester, find.text('Select visible'));
      await _tap(tester, find.text('Review interrupts'));
      expect(find.text('Interrupt selected agents?'), findsOneWidget);
      expect(client.interrupted, isEmpty);
      await _tap(tester, find.text('Cancel'));
      expect(find.text('2 eligible · 2 selected'), findsOneWidget);
      await _tap(tester, find.text('Review interrupts'));
      await _tap(tester, find.text('Interrupt tasks'));
      expect(
        find.text(
          'Interrupt acknowledged for 2 tasks. Waiting for Agent status.',
        ),
        findsOneWidget,
      );
      expect(client.interrupted, ['a', 'b']);
      expect(client.tabs, hasLength(2));
      expect(client.attachments, isEmpty);
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'changed active observation disables review; uncertain receipt reports partial outcome',
    (tester) async {
      final client = _Client();
      await _mount(tester, client);
      await _tap(tester, find.byTooltip('Manage agents'));
      await _tap(tester, find.text('Active tasks'));
      await _tap(tester, find.text('Select visible'));
      client.statuses[1] = _agent(
        'b',
        'w2',
        'working',
        revision: _nextRevision,
      );
      client.emitEvent('agentPresenceChanged');
      await _settle(tester);
      expect(find.text('1 changed selections'), findsOneWidget);
      final review = find.widgetWithText(FilledButton, 'Review interrupts');
      expect(tester.widget<FilledButton>(review).onPressed, isNull);
      await _tap(tester, find.text('Clear'));
      await _tap(tester, find.text('Select visible'));
      await _tap(tester, find.text('Review interrupts'));
      client.fail = true;
      await _tap(tester, find.text('Interrupt tasks'));
      expect(find.textContaining('Last request unconfirmed.'), findsOneWidget);
      expect(client.interrupted, ['a']);
      expect(tester.takeException(), isNull);
    },
  );
}
