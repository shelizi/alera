import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:flutter_test/flutter_test.dart';

const projects = [
  ProjectSummary(id: 'p1', name: 'Alera', repoPath: '/alera'),
  ProjectSummary(id: 'p2', name: 'Line Bridge', repoPath: '/line'),
];
const workspaces = [
  WorkspaceSummary(
    id: 'w1',
    projectId: 'p1',
    name: 'Editor',
    path: '/alera/editor',
  ),
  WorkspaceSummary(
    id: 'w2',
    projectId: 'p2',
    name: 'Image Queue',
    path: '/line/image',
  ),
];

AgentPresenceSummary agent(
  String id,
  String workspace,
  String state, {
  String type = 'codex',
  String prompt = '',
  DateTime? updatedAt,
  bool? interrupted,
  String? revision,
}) => AgentPresenceSummary(
  terminalSessionId: id,
  workspaceId: workspace,
  tabId: 'tab-$id',
  agentType: type,
  state: state,
  prompt: prompt,
  updatedAt: updatedAt,
  interrupted: interrupted,
  stateStartedAtRevision: revision,
);

void main() {
  test('all projects, urgency order, exact identity and newest first', () {
    final groups = buildMobileAgentDashboard(
      projects: projects,
      workspaces: workspaces,
      presence: [
        agent('a', 'w1', 'done'),
        agent('b', 'w2', 'working'),
        agent('c', 'w1', 'waiting', updatedAt: DateTime.utc(2026, 12, 1)),
        agent('d', 'w2', 'waiting', updatedAt: DateTime.utc(2026, 12, 2)),
      ],
    );
    expect(groups.map((g) => g.kind), [
      WorkspaceAgentGroupKind.waiting,
      WorkspaceAgentGroupKind.working,
      WorkspaceAgentGroupKind.done,
    ]);
    expect(groups.first.entries.map((e) => e.presence.tabId), [
      'tab-d',
      'tab-c',
    ]);
    expect(groups.first.entries.first.projectName, 'Line Bridge');
    expect(groups.first.entries.first.workspace.id, 'w2');
  });
  test('search spans project, workspace, agent and prompt', () {
    final groups = buildMobileAgentDashboard(
      projects: projects,
      workspaces: workspaces,
      query: ' LINE   Claude retry ',
      presence: [
        agent('a', 'w1', 'working', type: 'claude', prompt: 'retry'),
        agent('b', 'w2', 'working', type: 'claude', prompt: 'Retry queue'),
        agent('c', 'w2', 'working', prompt: 'Retry queue'),
      ],
    );
    expect(groups.single.entries.single.presence.terminalSessionId, 'b');
  });
  test('stale workspace and duplicates excluded; interruption wins', () {
    final groups = buildMobileAgentDashboard(
      projects: projects,
      workspaces: workspaces,
      presence: [
        agent('a', 'gone', 'waiting'),
        agent('b', 'w1', 'done', updatedAt: DateTime.utc(2026, 12, 1)),
        agent(
          'b',
          'w1',
          'working',
          interrupted: true,
          updatedAt: DateTime.utc(2026, 12, 2),
        ),
      ],
    );
    expect(groups.single.kind, WorkspaceAgentGroupKind.interrupted);
    expect(groups.single.entries.single.presence.terminalSessionId, 'b');
  });
  test('hidden waiting agents always surface for review, and stale receipts are pruned', () {
    final state = MobileAgentDashboardViewState();
    final groups = buildMobileAgentDashboard(
      projects: projects,
      workspaces: workspaces,
      presence: [agent('a', 'w1', 'waiting'), agent('b', 'w2', 'working')],
    );
    final waiting = groups.first.entries.single;
    state.toggleHidden(waiting);
    expect(state.hiddenCount, 1);
    expect(
      state
          .visibleGroups(
            groups,
            query: '',
            needsReviewOnly: false,
            showHidden: false,
          )
          .first
          .entries,
      isEmpty,
    );
    expect(
      state
          .visibleGroups(
            groups,
            query: '',
            needsReviewOnly: true,
            showHidden: false,
          )
          .first
          .entries
          .single
          .identity,
      waiting.identity,
    );
    expect(
      state
          .visibleGroups(
            groups,
            query: '',
            needsReviewOnly: false,
            showHidden: true,
          )
          .first
          .entries
          .single
          .identity,
      waiting.identity,
    );
    state.reconcile(groups.last.entries);
    expect(state.hiddenCount, 0);
  });

  test(
    'done acknowledgements guard exact completion epoch and prioritize unread',
    () {
      final state = MobileAgentDashboardViewState();
      const first = '2026-12-06T00:00:00.123456789Z';
      const second = '2026-12-06T00:00:00.123456790Z';
      List<MobileAgentDashboardGroup> project(String revision) =>
          buildMobileAgentDashboard(
            projects: projects,
            workspaces: workspaces,
            presence: [
              agent(
                'a',
                'w1',
                'done',
                revision: revision,
                updatedAt: DateTime.utc(2026, 12, 6),
              ),
              agent(
                'b',
                'w2',
                'done',
                revision: first,
                updatedAt: DateTime.utc(2026, 12, 5),
              ),
              agent('c', 'w1', 'done'),
            ],
          );
      final groups = project(first);
      final a = groups.single.entries.first;
      expect(state.isUnread(a), isTrue);
      expect(state.setRead(a, a, true), isTrue);
      expect(state.isUnread(a), isFalse);
      expect(
        state
            .visibleGroups(
              groups,
              query: '',
              needsReviewOnly: false,
              showHidden: false,
            )
            .single
            .entries
            .map((entry) => entry.identity.sessionId),
        ['b', 'a', 'c'],
      );
      final refreshed = project(second);
      final current = refreshed.single.entries.first;
      expect(state.setRead(a, current, true), isFalse);
      state.reconcile(refreshed.single.entries);
      expect(state.isUnread(current), isTrue);
      expect(state.setRead(current, current, true), isTrue);
      expect(state.setRead(current, current, false), isTrue);
      expect(state.isUnread(current), isTrue);
      expect(state.isUnread(refreshed.single.entries.last), isFalse);
    },
  );

  test('empty and no results are safe', () {
    expect(
      buildMobileAgentDashboard(
        projects: projects,
        workspaces: workspaces,
        presence: const [],
        query: 'nothing',
      ),
      isEmpty,
    );
  });
}
