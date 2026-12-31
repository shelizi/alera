import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/agent_turn_read_receipt.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_activity_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_feed.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_type_filter_provider.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

const _revision = '2026-12-26T01:02:03.123456789Z';
final _doneAt = DateTime.parse(_revision).microsecondsSinceEpoch;

MobileAgentActivity _turn(
  String tab, {
  int? at,
  int readAt = 0,
  int clearedAt = 0,
  bool assigned = false,
}) => MobileAgentActivity(
  tabId: tab,
  sessionId: 'session-$tab',
  agentType: 'codex',
  finishedAt: at ?? _doneAt,
  workspaceId: 'workspace-1',
  title: 'Title $tab',
  readAt: readAt,
  clearedAt: clearedAt,
  assigned: assigned,
  preview: 'Result $tab',
);

AgentPresenceSummary _presence(
  String tab,
  String state, {
  String agentType = 'codex',
}) => AgentPresenceSummary(
  terminalSessionId: 'session-$tab',
  workspaceId: 'workspace-1',
  tabId: tab,
  agentType: agentType,
  state: state,
  stateStartedAtRevision: _revision,
  prompt: 'Goal $tab',
);

const _workspace = WorkspaceSummary(
  id: 'workspace-1',
  projectId: 'project-1',
  name: 'Main',
  path: '/repo',
);
const _project = ProjectSummary(
  id: 'project-1',
  name: 'Alera',
  repoPath: '/repo',
);

class _FeedClient extends FakeTerminalClient
    implements MobileAgentActivityClient {
  @override
  bool supportsAgentActivity = true;
  List<MobileAgentActivity> turns = [];
  List<AgentPresenceSummary> presence = [];
  Completer<void>? held;
  bool refuse = false;
  final marks = <(MobileAgentActivityMark, List<MobileAgentTurn>)>[];

  @override
  Future<List<MobileAgentActivity>> listAgentActivity() async => turns;

  @override
  Future<void> markAgentActivity(
    MobileAgentActivityMark mark,
    List<MobileAgentTurn> changed,
  ) async {
    marks.add((mark, changed));
    await held?.future;
    if (refuse) throw StateError('refused');
    final at = {for (final turn in changed) turn.tabId: turn.finishedAt};
    turns = [
      for (final turn in turns)
        at[turn.tabId] == null ? turn : turn.marked(mark, at[turn.tabId]!),
    ];
  }

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async =>
      WorkspaceSidebarSnapshot(
        projects: const [_project],
        workspaces: const [_workspace],
        tags: const [],
        activity: const {},
        viewPrefs: const MobileViewPrefs(),
        confirmWorkspaceRemoval: true,
        agentPresence: presence,
      );
}

Future<ProviderContainer> _mount(
  WidgetTester tester,
  _FeedClient client,
  Widget home, {
  AgentTypeFilterStore? filterStore,
  bool settle = true,
}) async {
  addTearDown(client.dispose);
  final container = ProviderContainer(
    overrides: [
      terminalClientProvider('host-1').overrideWith((ref) async => client),
      workspaceClientProvider('host-1').overrideWith((ref) async => client),
      if (filterStore != null)
        mobileAgentTypeFilterStoreProvider.overrideWithValue(filterStore),
    ],
  );
  addTearDown(container.dispose);
  await tester.pumpWidget(
    UncontrolledProviderScope(
      container: container,
      child: MaterialApp(home: home),
    ),
  );
  if (settle) {
    await tester.pumpAndSettle();
  } else {
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 50));
    }
  }
  return container;
}

void main() {
  test('joins live Agents with finished turns', () {
    final rows = projectMobileAgentFeed(
      workspaces: const [_workspace],
      projects: const [_project],
      presence: [
        _presence('works', 'working'),
        _presence('done', 'done'),
        _presence('new', 'done'),
        _presence('cleared', 'done'),
        _presence('asks', 'waiting'),
      ],
      activity: {
        for (final turn in [
          _turn('done', readAt: _doneAt),
          _turn('new', at: _doneAt - 1, readAt: _doneAt - 1),
          _turn('cleared', readAt: _doneAt, clearedAt: _doneAt),
          _turn('asks', at: 1, readAt: 1),
          _turn('ended', at: _doneAt - 9, assigned: true),
        ])
          turn.tabId: turn,
      },
    );
    expect(
      [for (final row in rows) (row.tabId, row.group, row.unread)],
      [
        ('asks', MobileAgentFeedGroup.needsYou, false),
        ('works', MobileAgentFeedGroup.working, false),
        ('done', MobileAgentFeedGroup.finished, false),
        ('new', MobileAgentFeedGroup.finished, true),
        ('ended', MobileAgentFeedGroup.finished, true),
      ],
    );
    expect(rows[1].title, 'Codex');
    expect(rows[3].entry, isNull);
    expect(rows[4].presence, isNull);
    expect(rows[4].assigned, isTrue);
    expect(rows[4].text, 'Result ended');
  });

  test('the dashboard follows what other devices have read', () {
    final entry = MobileAgentDashboardEntry(
      presence: _presence('a', 'done'),
      workspace: _workspace,
      projectName: 'Alera',
    );
    final told = <bool>[];
    final view = MobileAgentDashboardViewState()
      ..onRead = (_, read) => told.add(read);
    expect(view.isUnread(entry), isTrue);
    view.followHost([entry], {'a': _turn('a', readAt: _doneAt)});
    expect(view.isUnread(entry), isFalse);
    view.followHost([entry], {'a': _turn('a', at: _doneAt - 1)});
    expect(view.isUnread(entry), isFalse, reason: 'an older turn says nothing');
    view.followHost([entry], {'a': _turn('a')});
    expect(view.isUnread(entry), isTrue);
    expect(told, isEmpty);
    view.setRead(entry, entry, true);
    expect(told, [true]);
  });

  test('a change shows at once and is undone when refused', () async {
    final client = _FeedClient()..turns = [_turn('a')];
    addTearDown(client.dispose);
    final container = ProviderContainer(
      overrides: [
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    final provider = mobileAgentActivityControllerProvider('host-1');
    container.listen(provider, (_, _) {});
    await container.read(provider.future);
    bool unread() => container.read(provider).value!['a']!.unread;

    client.held = Completer();
    final saved = container.read(provider.notifier).mark(
      MobileAgentActivityMark.read,
      [_turn('a').turn],
    );
    expect(unread(), isFalse);
    client.emitEvent('agentActivityChanged');
    await pumpEventQueue();
    expect(unread(), isFalse, reason: 'the list is older than the change');
    client.refuse = true;
    client.held!.complete();
    expect(await saved, isFalse);
    expect(unread(), isTrue);

    client.turns = [_turn('a', readAt: _doneAt)];
    client.emitEvent('agentActivityChanged');
    await pumpEventQueue();
    expect(unread(), isFalse);
  });

  test('an older Host keeps no activity', () async {
    final client = _FeedClient()..supportsAgentActivity = false;
    addTearDown(client.dispose);
    final container = ProviderContainer(
      overrides: [
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    final provider = mobileAgentActivityControllerProvider('host-1');
    container.listen(provider, (_, _) {});
    expect(await container.read(provider.future), isNull);
  });

  testWidgets('the list marks, clears and switches to the dashboard', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 740);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final client = _FeedClient()
      ..presence = [_presence('a', 'done'), _presence('b', 'waiting')]
      ..turns = [_turn('a'), _turn('ended', at: _doneAt - 5, readAt: _doneAt)];
    final container = await _mount(
      tester,
      client,
      const MobileAgentDashboardScreen(hostId: 'host-1'),
    );
    expect(tester.takeException(), isNull);
    expect(find.text('Needs You (1)'), findsOneWidget);
    expect(find.text('Finished (2)'), findsOneWidget);
    expect(find.text('Title a'), findsOneWidget);
    final count = mobileAgentAttentionCountProvider('host-1');
    expect(container.read(count), 2);

    await tester.tap(find.byKey(const ValueKey('agent-feed-unread-only')));
    await tester.pumpAndSettle();
    expect(find.text('Title ended'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('agent-feed-actions')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Mark All as Read'));
    await tester.pumpAndSettle();
    expect(client.marks.single.$1, MobileAgentActivityMark.read);
    expect(client.marks.single.$2, [(tabId: 'a', finishedAt: _doneAt)]);
    expect(find.text('Title a'), findsNothing);
    expect(container.read(count), 1);

    await tester.tap(find.byKey(const ValueKey('agent-feed-unread-only')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('agent-feed-actions')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Clear Finished'));
    await tester.pumpAndSettle();
    expect(find.text('Finished (2)'), findsNothing);
    expect(client.marks.last.$2, hasLength(2));

    await tester.tap(find.byTooltip('Show Dashboard'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('dashboard-needs-you')), findsOneWidget);
    await tester.tap(find.byTooltip('Show Activity List'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('agent-feed-project')), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('other terminals start closed and every row can close its tab', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 740);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final client = _FeedClient()
      ..presence = [_presence('a', 'waiting')]
      ..turns = [_turn('a')]
      ..tabs = [
        fakeTab(id: 'a', title: 'Codex'),
        fakeTab(id: 'shell', title: 'Dev server'),
      ];
    int scans() => client.calls.where((c) => c.startsWith('listTabs')).length;
    await _mount(
      tester,
      client,
      const MobileAgentDashboardScreen(hostId: 'host-1'),
    );
    expect(find.text('Other Terminals'), findsOneWidget);
    expect(find.text('Dev server'), findsNothing);
    expect(scans(), 0);

    await tester.tap(find.byKey(const ValueKey('other-terminals')));
    await tester.pumpAndSettle();
    expect(find.text('Other Terminals (1)'), findsOneWidget);
    expect(find.text('Dev server'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('other-terminals')));
    await tester.pumpAndSettle();
    expect(find.text('Dev server'), findsNothing);

    // A search opens it and reads nothing again.
    for (final text in ['d', 'dev', 'dev server']) {
      await tester.enterText(find.byType(TextField), text);
      await tester.pumpAndSettle();
      expect(find.text('Dev server'), findsOneWidget);
    }
    expect(scans(), 1);
    await tester.enterText(find.byType(TextField), '');
    await tester.pumpAndSettle();
    expect(find.text('Dev server'), findsNothing);

    await tester.tap(find.byKey(const ValueKey('agent-feed-row-actions-a')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Close Tab'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Stop Codex in Main'), findsOneWidget);
    await tester.tap(find.widgetWithText(FilledButton, 'Close'));
    await tester.pumpAndSettle();
    expect(client.calls, contains('terminate session-a'));
    expect(client.tabs.map((tab) => tab.id), ['shell']);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a shown terminal reads its turn once and a hidden one never', (
    tester,
  ) async {
    final client = _FeedClient()
      ..turns = [_turn('a'), _turn('b')]
      ..refuse = true;
    Widget receipt(String tab, bool active) => AgentTurnReadReceipt(
      hostId: 'host-1',
      tabId: tab,
      active: active,
      child: const SizedBox(),
    );
    await _mount(
      tester,
      client,
      Column(children: [receipt('a', true), receipt('b', false)]),
    );
    expect(client.marks, hasLength(1), reason: 'a refusal is not repeated');
    expect(client.marks.single.$2, [(tabId: 'a', finishedAt: _doneAt)]);
  });

  testWidgets('filters feed and dashboard by shared persisted Agent type', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(420, 840);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final store = _MemoryFilterStore();
    final client = _FeedClient()
      ..presence = [
        _presence('a', 'waiting', agentType: 'antigravity'),
        _presence('b', 'working', agentType: 'claude'),
        _presence('c', 'done', agentType: ''),
      ]
      ..turns = [_turn('c')];
    await _mount(
      tester,
      client,
      const MobileAgentDashboardScreen(hostId: 'host-1'),
      filterStore: store,
      settle: false,
    );

    Future<void> openMenu(String prefix) async {
      await tester.tap(find.byKey(ValueKey('$prefix-menu')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
    }

    expect(find.text('All Agents'), findsOneWidget);
    await openMenu('mobile-agent-feed-type-filter');
    // The counts are in the menu only.
    expect(find.text('Antigravity (1)'), findsOneWidget);
    expect(find.text('Claude Code (1)'), findsOneWidget);
    expect(find.text('Unknown (1)'), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey('mobile-agent-feed-type-filter-agy')),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Goal a'), findsOneWidget);
    expect(find.text('Goal b'), findsNothing);
    expect(store.saved, {'agy'});
    // The menu stays open, and the closed field names the one type.
    expect(
      find.byKey(const ValueKey('mobile-agent-feed-type-filter-claude')),
      findsOneWidget,
    );
    expect(
      find.descendant(
        of: find.byKey(const ValueKey('mobile-agent-feed-type-filter-menu')),
        matching: find.text('Antigravity'),
      ),
      findsOneWidget,
    );
    await openMenu('mobile-agent-feed-type-filter');

    await tester.tap(find.byTooltip('Show Dashboard'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    await openMenu('mobile-dashboard-type-filter');
    expect(
      find.byKey(const ValueKey('mobile-dashboard-type-filter-agy')),
      findsOneWidget,
    );
    expect(find.text('Goal a'), findsOneWidget);
    expect(find.text('Goal b'), findsNothing);

    await tester.tap(
      find.byKey(const ValueKey('mobile-dashboard-type-filter-clear')),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(store.saved, isEmpty);
    await tester.pumpWidget(const SizedBox());
  });
}

class _MemoryFilterStore implements AgentTypeFilterStore {
  _MemoryFilterStore([Set<String> initial = const {}])
    : saved = Set<String>.from(initial);
  Set<String> saved;
  @override
  Future<Set<String>> load() async => Set<String>.from(saved);
  @override
  Future<void> save(Set<String> keys) async {
    saved = Set<String>.from(keys);
  }
}
