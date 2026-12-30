import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_agents.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_row.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_rows.dart';
import 'package:alera_web/src/features/workbench/domain/sidebar_order.dart';
import 'package:alera_web/src/features/workbench/domain/workspace_visits.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart';

/// Rows as text, indented as on screen: `+` is open and `-` is closed.
List<String> _shown(SidebarListing listing) => [
  for (final row in listing.rows())
    switch (row) {
      SidebarProjectRow() =>
        '${row.collapsed ? '-' : '+'}${row.project.id} ${row.count}',
      SidebarGroupRow() =>
        '${'  ' * row.indent}${row.collapsed ? '-' : '+'}'
            '[${row.label}] ${row.count}',
      SidebarWorkspaceRow() => '${'  ' * row.indent}${row.workspace.id}',
    },
];

SidebarListing _listing({
  List<WorkspaceSummary>? workspaces,
  MobileViewPrefs prefs = const .new(),
  List<AgentPresenceSummary> agents = const [],
  Map<String, MobileAgentActivity>? activity,
  Set<String> buckets = const {},
  String query = '',
  String? selected,
}) => SidebarListing(
  projects: [project('site'), project('alera')],
  workspaces:
      workspaces ??
      [
        workspace('zeta', main: true),
        workspace('beta'),
        workspace('alpha', pinned: true),
        workspace('child', parent: 'beta'),
        workspace('old', archived: true),
      ],
  sections: [section('Later')],
  prefs: prefs,
  agents: agents,
  activity: activity,
  terminalCounts: const {'child': 1},
  selectedId: selected,
  expandedBuckets: buckets,
  query: query,
);

void main() {
  test('projects list what is in use, then Not Active and Archived', () {
    // beta is not in use itself, but child below it is.
    expect(_shown(_listing()), [
      '+[Pinned] 1',
      'alpha',
      '+alera 4',
      '  zeta',
      '  beta',
      '    child',
      '  -[Not Active] 1',
      '  -[Archived] 1',
      '+site 0',
    ]);
    expect(
      _shown(
        _listing(
          selected: 'alpha',
          buckets: {'archived:alera'},
          prefs: const .new(pinnedSectionCollapsed: true),
        ),
      ),
      [
        '-[Pinned] 1',
        '+alera 4',
        '  zeta',
        '  alpha',
        '  beta',
        '    child',
        '  +[Archived] 1',
        '    old',
        '+site 0',
      ],
    );
  });

  test('a filter or a search hides empty projects and opens the groups', () {
    expect(_shown(_listing(query: 'OLD')), [
      '+alera 0',
      '  +[Archived] 1',
      '    old',
    ]);
    expect(_shown(_listing(query: 'site')), isEmpty);
    expect(
      _shown(_listing(prefs: const .new(workspaceKindFilter: .defaultOnly))),
      ['+alera 1', '  zeta'],
    );
    expect(_shown(_listing(prefs: const .new(selectedProjectIds: {'site'}))), [
      '+site 0',
    ]);
  });

  test('pinned workspaces are not repeated when that is off', () {
    final rows = _shown(
      _listing(prefs: const .new(showPinnedWorkspacesBelow: false)),
    );
    expect(rows.where((row) => row.trim() == 'alpha'), hasLength(1));
    expect(rows, isNot(contains('+site 0')));
  });

  test('without groups All follows Pinned', () {
    expect(_shown(_listing(prefs: const .new(groupBy: .none))), [
      '+[Pinned] 1',
      'alpha',
      '+[All] 3',
      'zeta',
      'beta',
      '  child',
      '-[Not Active] 1',
      '-[Archived] 1',
    ]);
  });

  test('sections put the workspaces without one in Others', () {
    expect(
      _shown(
        _listing(
          prefs: const .new(groupBy: .section, othersSectionCollapsed: true),
          workspaces: [
            workspace('one', main: true, section: 'Later'),
            workspace('two', main: true, project: 'site', section: 'gone'),
          ],
        ),
      ),
      ['+[Later] 1', '  one', '-[Others] 1'],
    );
  });

  test('the manual order decides, and the unknown come last by name', () {
    final rows = _shown(
      _listing(
        prefs: const .new(
          projectSort: .manual,
          projectOrder: ['site', 'alera'],
          workspaceSort: .manual,
          workspaceOrder: ['beta', 'zeta'],
        ),
      ),
    );
    expect(rows.skip(2).take(4), [
      '+site 0',
      '+alera 4',
      '  beta',
      '    child',
    ]);
  });

  test('a project counts its Agents, results nobody saw on their own', () {
    final done = agent('t2', 'beta', state: 'done');
    final rows = _listing(
      agents: [
        agent('t1', 'zeta'),
        done,
        agent('t3', 'zeta', state: 'done'),
      ],
      activity: {
        't2': MobileAgentActivity(
          tabId: 't2',
          sessionId: 't2',
          agentType: 'claude',
          finishedAt: done.stateStartedMicroseconds,
        ),
      },
    ).rows();
    expect(rows.whereType<SidebarProjectRow>().first.agents, {
      SidebarAgentState.doneUnread: 1,
      SidebarAgentState.working: 1,
      SidebarAgentState.done: 1,
    });
  });

  test('Collapse All closes everything and Expand All opens it again', () {
    const prefs = MobileViewPrefs();
    final listing = _listing(prefs: prefs);
    final targets = listing.collapseTargets();
    expect(listing.isCollapsed(targets, const {}), isFalse);
    final closed = withSidebarCollapsed(prefs, targets, collapsed: true);
    expect(closed.collapsedProjectIds, {'alera', 'site'});
    expect(closed.collapsedParentWorkspaceIds, {'beta'});

    final after = _listing(prefs: closed);
    final shown = after.collapseTargets();
    expect(after.isCollapsed(shown, const {}), isTrue);
    // The parents are out of sight now, but have to open too.
    expect(shown.parents, isEmpty);
    final opened = withSidebarCollapsed(
      closed,
      after.collapseTargets(deep: true),
      collapsed: false,
    );
    expect(opened.collapsedProjectIds, isEmpty);
    expect(opened.collapsedParentWorkspaceIds, isEmpty);
  });

  test('a dropped row takes the place of the other', () {
    List<String>? move(String source, String target) => movedInSidebar(
      saved: const ['b', 'gone', 'a'],
      visible: const ['b', 'a', 'c'],
      known: const ['a', 'b', 'c', 'hidden'],
      source: source,
      target: target,
    );
    expect(move('b', 'c'), ['a', 'c', 'b', 'hidden']);
    expect(move('c', 'b'), ['c', 'b', 'a', 'hidden']);
    expect(move('a', 'a'), isNull);
    expect(move('gone', 'a'), isNull);
  });

  test('Go Back skips workspaces that are gone', () {
    final visits = [
      'a',
      'b',
      'c',
    ].fold(const WorkspaceVisits(), (visits, id) => visits.visit(id));
    expect(visits.visit('c'), same(visits));
    final back = visits.move(-1, (id) => id != 'b')!;
    expect(back.current, 'a');
    expect(back.move(-1, (_) => true), isNull);
    expect(back.move(1, (_) => true)?.current, 'b');
    expect(back.visit('d').ids, ['a', 'd']);
  });

  test('recovered agent with unknown state shows Status unknown', () {
    const presence = AgentPresenceSummary(
      terminalSessionId: 's1',
      workspaceId: 'w1',
      tabId: 't1',
      agentType: 'grok',
      state: 'unknown',
    );
    final agent = SidebarAgent.of(presence, null);
    expect(agent.state, SidebarAgentState.unknown);
    expect(agent.state.label, 'Status unknown');
    expect(
      agent.description((s, [p = const {}]) => s),
      'Grok Build · Status unknown',
    );
  });
}
