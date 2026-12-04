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
}) => AgentPresenceSummary(
  terminalSessionId: id,
  workspaceId: workspace,
  tabId: 'tab-$id',
  agentType: type,
  state: state,
  prompt: prompt,
  updatedAt: updatedAt,
  interrupted: interrupted,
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
