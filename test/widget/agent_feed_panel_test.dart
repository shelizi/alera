import 'package:alera/src/features/agent_status/application/agent_activity_controller.dart';
import 'package:alera/src/features/agent_status/application/agent_status_controller.dart';
import 'package:alera/src/features/agent_status/domain/agent_activity.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/management_agent/application/management_open_agents.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/agent_feed_projection.dart';
import 'package:alera/src/features/workbench/application/agent_type_filter_provider.dart';
import 'package:alera/src/features/workbench/application/global_agent_dashboard_navigation.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/agent_feed_panel.dart';
import 'package:alera/src/features/workbench/presentation/global_agent_dashboard_dialog.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_agent_link_test.dart' show RoomAgentsHost;

final _now = DateTime.now().toUtc().subtract(const Duration(minutes: 5));

AgentStatusEntry _status(
  String id,
  AgentStatusState state, {
  AgentType agentType = AgentType.claude,
  DateTime? stateStartedAt,
}) => AgentStatusEntry(
  terminalSessionId: 'session-$id',
  workspaceId: 'workspace-a',
  tabId: id,
  agentType: agentType,
  state: state,
  prompt: 'Prompt $id',
  updatedAt: _now,
  stateStartedAt: stateStartedAt ?? _now,
);

AgentActivityEntry _finished(
  String id, {
  bool read = false,
  bool assigned = false,
  AgentType agentType = AgentType.codex,
}) => AgentActivityEntry(
  tabId: id,
  sessionId: 'session-$id',
  agentType: agentType,
  finishedAt: _now.microsecondsSinceEpoch,
  readAt: read ? _now.microsecondsSinceEpoch : 0,
  assigned: assigned,
  preview: 'Report $id',
);

WorkbenchState _workbench(List<String> a, List<String> b) {
  Project project(String id) => Project(
    id: id,
    name: 'Project $id',
    repoPath: 'C:/fixture/$id',
    createdAt: _now,
    updatedAt: _now,
  );
  Workspace workspace(String id) => Workspace(
    id: 'workspace-$id',
    projectId: id,
    name: 'main',
    path: 'C:/fixture/$id',
    createdAt: _now,
    updatedAt: _now,
    kind: WorkspaceKind.main,
    status: WorkspaceStatus.active,
  );
  List<WorkspaceTabRecord> tabs(String id, List<String> names) => [
    for (final name in names)
      WorkspaceTabRecord(
        id: name,
        workspaceId: 'workspace-$id',
        title: 'Tab $name',
        createdAt: _now,
        updatedAt: _now,
        payload: {'terminalSessionId': 'session-$name'},
      ),
  ];
  return WorkbenchState(
    projects: [project('a'), project('b')],
    workspacesByProject: {
      'a': [workspace('a')],
      'b': [workspace('b')],
    },
    tabsByWorkspace: {'workspace-a': tabs('a', a), 'workspace-b': tabs('b', b)},
  );
}

void main() {
  late ProviderContainer container;
  late _Workbench workbench;
  late List<(String, List<Object?>)> sent;

  Future<void> pump(
    WidgetTester tester, {
    required WorkbenchState state,
    Map<String, AgentStatusEntry> statuses = const {},
    List<AgentActivityEntry>? activity,
    AgentTypeFilterStore? filterStore,
    Widget child = const AgentFeedPanel(query: ''),
  }) async {
    await tester.binding.setSurfaceSize(const Size(1200, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    workbench = _Workbench(state);
    sent = [];
    container = ProviderContainer(
      overrides: [
        workbenchControllerProvider.overrideWith(() => workbench),
        agentStatusControllerProvider.overrideWith(() => _Statuses(statuses)),
        if (filterStore != null)
          agentTypeFilterStoreProvider.overrideWithValue(filterStore),
      ],
    );
    addTearDown(container.dispose);
    if (activity != null) {
      container.read(agentActivityControllerProvider.notifier).replace(
        activity,
        (type, payload) async {
          sent.add((type, payload['items']! as List<Object?>));
          return null;
        },
      );
    }
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(home: Scaffold(body: child)),
      ),
    );
    await tester.pumpAndSettle();
  }

  double top(WidgetTester tester, String text) =>
      tester.getTopLeft(find.text(text)).dy;

  testWidgets('groups live, ended and waiting Agents of every project', (
    tester,
  ) async {
    await pump(
      tester,
      state: _workbench(['working', 'waiting', 'plain'], ['ended']),
      statuses: {
        'session-working': _status('working', AgentStatusState.working),
        'session-waiting': _status('waiting', AgentStatusState.waiting),
      },
      // The running Agent has an earlier result that nobody has seen.
      activity: [_finished('ended', assigned: true), _finished('working')],
    );
    expect(top(tester, 'Needs You (1)'), lessThan(top(tester, 'Tab waiting')));
    expect(top(tester, 'Tab waiting'), lessThan(top(tester, 'Working (1)')));
    expect(top(tester, 'Tab working'), lessThan(top(tester, 'Finished (1)')));
    expect(find.text('Report ended'), findsOneWidget);
    expect(find.text('Prompt working'), findsOneWidget);
    expect(find.text('Assigned'), findsNWidgets(1));
    expect(find.text('5m ago'), findsNWidgets(3));
    expect(find.text('Tab plain'), findsNothing);
    expect(container.read(agentFeedAttentionCountProvider), 3);
  });

  testWidgets('opening a row reads it and shows its tab', (tester) async {
    await pump(
      tester,
      state: _workbench([], ['ended']),
      activity: [_finished('ended')],
    );
    container.read(globalAgentDashboardNavigationProvider.notifier).open();
    await tester.tap(find.text('Tab ended'));
    await tester.pumpAndSettle();
    expect(workbench.selected, ('workspace-b', 'ended'));
    expect(container.read(globalAgentDashboardNavigationProvider), isFalse);
    expect(sent.single.$1, 'agentActivity.markRead');
    expect(container.read(agentFeedAttentionCountProvider), 0);
  });

  testWidgets('a waiting Agent cannot be cleared, finished ones can', (
    tester,
  ) async {
    await pump(
      tester,
      state: _workbench(['waiting'], ['one', 'two']),
      statuses: {
        'session-waiting': _status('waiting', AgentStatusState.waiting),
      },
      activity: [_finished('one'), _finished('two', read: true)],
    );
    await tester.tap(find.text('Tab waiting'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<PopupMenuItem<AgentActivityMark?>>(
            find.ancestor(
              of: find.text('Clear'),
              matching: find.byType(PopupMenuItem<AgentActivityMark?>),
            ),
          )
          .enabled,
      isFalse,
    );
    await tester.tapAt(const Offset(5, 890));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Mark All as Read'));
    await tester.pumpAndSettle();
    expect(sent.last.$2, hasLength(1));
    await tester.tap(find.text('Clear Finished'));
    await tester.pumpAndSettle();
    expect(sent.last.$1, 'agentActivity.clear');
    expect(sent.last.$2, hasLength(2));
    expect(find.text('Tab one'), findsNothing);
    expect(find.text('Tab waiting'), findsOneWidget);
  });

  testWidgets('an Agent is added to the group chat from its row', (
    tester,
  ) async {
    await pump(
      tester,
      state: _workbench([], ['ended', 'other']),
      activity: [_finished('ended'), _finished('other')],
    );
    final host = RoomAgentsHost(['ended', 'other']);
    container.read(managementOpenAgentsProvider.notifier).follow(host.agents);
    addTearDown(host.agents.dispose);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Tab ended'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add to Chat'));
    await tester.pumpAndSettle();
    expect(host.asked.last, {'workspaceId': 'workspace', 'tabId': 'ended'});
    expect(find.text('In the Chat'), findsOneWidget);
    // Nothing else was chosen in the same menu.
    expect(sent, isEmpty);
    await tester.tap(find.text('Tab ended'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove from Chat'));
    await tester.pumpAndSettle();
    expect(find.text('In the Chat'), findsNothing);
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
  });

  testWidgets('filters by project and by unread', (tester) async {
    await pump(
      tester,
      state: _workbench(['one'], ['two', 'three']),
      activity: [
        _finished('one'),
        _finished('two'),
        _finished('three', read: true),
      ],
    );
    await tester.tap(find.text('Unread Only'));
    await tester.pumpAndSettle();
    expect(find.text('Tab three'), findsNothing);
    await tester.tap(find.byKey(const Key('agent-feed-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Project a').last);
    await tester.pumpAndSettle();
    expect(find.text('Tab one'), findsOneWidget);
    expect(find.text('Tab two'), findsNothing);
  });

  testWidgets('the page offers the list only when the Host keeps activity', (
    tester,
  ) async {
    await pump(
      tester,
      state: _workbench(['one'], []),
      activity: [_finished('one')],
      child: const GlobalAgentDashboardPage(),
    );
    expect(find.byType(AgentFeedPanel), findsOneWidget);
    await tester.tap(find.byTooltip('Show Board'));
    await tester.pumpAndSettle();
    expect(find.byType(AgentFeedPanel), findsNothing);
    await tester.tap(find.byTooltip('Show List'));
    await tester.pumpAndSettle();
    expect(find.byType(AgentFeedPanel), findsOneWidget);

    container.read(agentActivityControllerProvider.notifier).unsupported();
    await tester.pumpAndSettle();
    expect(find.byType(AgentFeedPanel), findsNothing);
    expect(find.byTooltip('Show List'), findsNothing);
  });

  testWidgets('builds only the visible rows of a long list', (tester) async {
    final ids = [for (var i = 0; i < 200; i++) 'n$i'];
    await pump(
      tester,
      state: _workbench(ids, []),
      activity: [for (final id in ids) _finished(id)],
    );
    expect(find.text('Finished (200)'), findsOneWidget);
    expect(find.textContaining('Report ').evaluate().length, lessThan(40));
    await tester.drag(find.byType(ListView), const Offset(0, -20000));
    await tester.pumpAndSettle();
    expect(find.text('Finished (200)'), findsNothing);
  });

  testWidgets('keeps stable order within each group across updates', (
    tester,
  ) async {
    final earlier = _now.subtract(const Duration(minutes: 2));
    await pump(
      tester,
      state: _workbench(['a', 'b', 'c'], ['d']),
      statuses: {
        'session-a': _status(
          'a',
          AgentStatusState.working,
          stateStartedAt: earlier,
        ),
        'session-b': _status(
          'b',
          AgentStatusState.working,
          stateStartedAt: _now,
        ),
        'session-c': _status(
          'c',
          AgentStatusState.waiting,
          stateStartedAt: earlier,
        ),
      },
      activity: [_finished('d')],
    );
    expect(top(tester, 'Tab c'), lessThan(top(tester, 'Tab b')));
    expect(top(tester, 'Tab b'), lessThan(top(tester, 'Tab a')));
    expect(top(tester, 'Tab a'), lessThan(top(tester, 'Tab d')));
  });

  testWidgets('shares persisted Agent type filter between list and board', (
    tester,
  ) async {
    final store = _MemoryFilterStore();
    await pump(
      tester,
      state: _workbench(['claude-live', 'agy-live'], ['codex-done']),
      statuses: {
        'session-claude-live': _status(
          'claude-live',
          AgentStatusState.working,
          agentType: AgentType.claude,
        ),
        'session-agy-live': _status(
          'agy-live',
          AgentStatusState.waiting,
          agentType: AgentType.agy,
        ),
      },
      activity: [_finished('codex-done', agentType: AgentType.codex)],
      filterStore: store,
      child: const GlobalAgentDashboardPage(),
    );

    expect(find.text('Claude Code (1)'), findsOneWidget);
    expect(find.text('Antigravity (1)'), findsOneWidget);
    expect(find.text('Codex (1)'), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey('agent-feed-type-filter-claude')),
    );
    await tester.pumpAndSettle();
    expect(find.text('Tab claude-live'), findsOneWidget);
    expect(find.text('Tab agy-live'), findsNothing);
    expect(find.text('Tab codex-done'), findsNothing);
    expect(store.saved, {'claude'});

    await tester.tap(find.byTooltip('Show Board'));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('global-agent-type-filter-claude')),
      findsOneWidget,
    );
    expect(find.text('Claude Code (1)'), findsOneWidget);
    expect(find.text('Antigravity (1)'), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey('global-agent-type-filter-clear')),
    );
    await tester.pumpAndSettle();
    expect(store.saved, isEmpty);
  });

  testWidgets(
    'shows filtered-out empty state and keeps absent selected type at zero',
    (tester) async {
      final store = _MemoryFilterStore({'devin'});
      await pump(
        tester,
        state: _workbench(['one'], []),
        activity: [_finished('one', agentType: AgentType.codex)],
        filterStore: store,
      );

      expect(find.text('Devin (0)'), findsOneWidget);
      expect(
        find.text('No Agents match the selected types: Devin'),
        findsOneWidget,
      );
      await tester.tap(
        find.byKey(const ValueKey('agent-feed-type-filter-empty-clear')),
      );
      await tester.pumpAndSettle();
      expect(find.text('Tab one'), findsOneWidget);
      expect(store.saved, isEmpty);
    },
  );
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

class _Workbench extends WorkbenchController {
  _Workbench(this.initial);
  final WorkbenchState initial;
  (String, String)? selected;
  @override
  WorkbenchState build() => initial;
  @override
  Future<void> selectWorkspaceTab({
    required String workspaceId,
    required String tabId,
  }) async => selected = (workspaceId, tabId);
}

class _Statuses extends AgentStatusController {
  _Statuses(this.initial);
  final Map<String, AgentStatusEntry> initial;
  @override
  Map<String, AgentStatusEntry> build() => initial;
}
