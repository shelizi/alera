import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/terminal_agent_identity.dart';
import 'package:alera/src/features/workbench/application/workbench_agent_activity_sort.dart';
import 'package:alera/src/features/workbench/application/workbench_listing.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera/src/features/workbench/application/workspace_agent_status_projection.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter_test/flutter_test.dart';

final _now = DateTime.utc(2026, 12, 26);

void main() {
  final codex = _tab('codex', payload: const {'agentType': 'codex'});
  final claude = _tab('claude', payload: const {'agentType': 'claude'});
  final shell = _tab('shell');

  WorkbenchWorkspaceRow rowOf(
    List<WorkspaceTabRecord> tabs, {
    Map<String, AgentStatusEntry> statuses = const {},
    Map<String, TerminalAgentIdentity> identities = const {},
    WorkspaceAgentRunProjectionCache? cache,
  }) => _rows(
    tabs,
    statuses: statuses,
    identities: identities,
    cache: cache,
  ).whereType<WorkbenchWorkspaceRow>().single;

  test('open Agent tabs stay listed after a restart without any status', () {
    final rows = _rows([codex, shell, claude]);
    final row = rows.whereType<WorkbenchWorkspaceRow>().single;

    expect(_ids(row), ['codex', 'claude']);
    expect(row.agentRuns.map((run) => run.agentType), [
      AgentType.codex,
      AgentType.claude,
    ]);
    expect(row.agentRuns.map((run) => run.status), [null, null]);
    expect(row.aggregateStatus, isNull);
    expect(row.agentRunGroups, isEmpty);
    expect(
      rows.whereType<WorkbenchProjectHeaderRow>().single.agentCounts,
      isEmpty,
    );
  });

  test('every persisted launch form names the Agent of the tab', () {
    for (final payload in <Map<String, Object?>>[
      {'agentType': 'claude'},
      {
        'agentProfileLaunchV1': {'agentType': 'claude'},
      },
      {
        'pendingAgentPrompt': {'agent': 'claude'},
      },
      {
        'orchestrationSpawn': {'agent': 'claude'},
      },
    ]) {
      expect(
        displayAgentTypeForTab(_tab('a', payload: payload), const {}),
        AgentType.claude,
        reason: '$payload',
      );
    }
    expect(
      displayAgentTypeForTab(
        _tab('a', payload: const {'agentType': 'antigravity'}),
        const {},
      ),
      AgentType.agy,
    );
    expect(
      displayAgentTypeForTab(
        _tab('a', payload: const {'agentType': 'unknown'}),
        const {},
      ),
      isNull,
    );
    expect(
      displayAgentTypeForTab(
        _tab('a', kind: .editor, payload: const {'agentType': 'claude'}),
        const {},
      ),
      isNull,
    );
  });

  test('counters and sorting only see the Agents with a status', () {
    final row = rowOf(
      [codex, claude],
      statuses: {'claude': _status(claude, .waiting)},
    );

    expect(_ids(row), ['codex', 'claude']);
    expect(row.aggregateStatus?.state, AgentStatusState.waiting);
    expect(row.agentRunGroups.single.kind, WorkspaceAgentGroupKind.waiting);
    expect(row.agentRunGroups.single.runs.single.tab, claude);
    expect(pendingReviewAgentCount(row.agentRuns), 1);
    expect(
      workspaceAttentionFromRuns([row.agentRuns.first], now: _now),
      same(WorkspaceAttention.idle),
    );
  });

  test('a live status updates the entry in place and its end keeps it', () {
    final cache = WorkspaceAgentRunProjectionCache();
    final tabs = [codex, claude];
    final quiet = rowOf(tabs, cache: cache);
    final live = rowOf(
      tabs,
      cache: cache,
      statuses: {'codex': _status(codex, .working)},
    );
    final ended = rowOf(tabs, cache: cache);

    expect(rowOf(tabs, cache: cache).agentRuns, same(ended.agentRuns));
    for (final row in [quiet, live, ended]) {
      expect(_ids(row), ['codex', 'claude']);
    }
    expect(live.agentRuns.first.status?.state, AgentStatusState.working);
    expect(live.agentRuns.last, same(quiet.agentRuns.last));
    expect(ended.agentRuns.first.status, isNull);
  });

  test('a closed tab disappears', () {
    final cache = WorkspaceAgentRunProjectionCache();
    expect(_ids(rowOf([codex, claude], cache: cache)), ['codex', 'claude']);
    expect(_ids(rowOf([claude], cache: cache)), ['claude']);
    expect(_ids(rowOf([shell], cache: cache)), isEmpty);
  });

  test('the Agent the Host sees in a terminal is listed without a status', () {
    TerminalAgentIdentity seen(String tabId, {String workspace = 'w'}) =>
        (workspaceId: workspace, tabId: tabId, agentType: .grok);
    final cache = WorkspaceAgentRunProjectionCache();

    final row = rowOf(
      [codex, shell],
      identities: {'codex': seen('codex'), 'shell': seen('shell')},
      cache: cache,
    );
    expect(row.agentRuns.map((run) => run.agentType), [
      AgentType.grok,
      AgentType.grok,
    ]);
    // The program ended: the tab opened for Codex remains, the shell does not.
    final after = rowOf([codex, shell], cache: cache);
    expect(after.agentRuns.single.agentType, AgentType.codex);
    expect(
      rowOf(
        [shell],
        identities: {'shell': seen('shell', workspace: 'other')},
      ).agentRuns,
      isEmpty,
    );
  });

  test('decodes only running terminals that hold a known Agent', () {
    Map<String, Object?> item(String id, Map<String, Object?> fields) => {
      'handle': id,
      'workspaceId': 'w',
      'tabId': 'tab-$id',
      'running': true,
      ...fields,
    };
    final decoded = decodeTerminalAgentIdentities({
      'items': [
        item('a', {'displayAgentType': 'claude', 'agentType': 'codex'}),
        item('b', {'agentType': 'codex'}),
        item('c', {'displayAgentType': 'claude', 'running': false}),
        item('d', const {}),
        item('e', {'displayAgentType': 'unknown'}),
        'broken',
      ],
    });

    expect(decoded, {
      'a': (workspaceId: 'w', tabId: 'tab-a', agentType: AgentType.claude),
      'b': (workspaceId: 'w', tabId: 'tab-b', agentType: AgentType.codex),
    });
    expect(decodeTerminalAgentIdentities(null), isNull);
    expect(decodeTerminalAgentIdentities(const {}), isNull);
  });
}

List<String> _ids(WorkbenchWorkspaceRow row) => [
  for (final run in row.agentRuns) run.tab.id,
];

List<WorkbenchSidebarRow> _rows(
  List<WorkspaceTabRecord> tabs, {
  Map<String, AgentStatusEntry> statuses = const {},
  Map<String, TerminalAgentIdentity> identities = const {},
  WorkspaceAgentRunProjectionCache? cache,
}) {
  final project = Project(
    id: 'p',
    name: 'Project',
    repoPath: '/repo',
    createdAt: _now,
    updatedAt: _now,
  );
  final workspace = Workspace(
    id: 'w',
    projectId: project.id,
    name: 'Main',
    path: '/repo',
    createdAt: _now,
    updatedAt: _now,
    kind: .main,
    status: .active,
  );
  return buildSidebarRows(
    WorkbenchState(
      projects: [project],
      workspacesByProject: {
        project.id: [workspace],
      },
      tabsByWorkspace: {workspace.id: tabs},
      viewPrefs: .defaults,
      bootstrapped: true,
    ),
    agentStatuses: statuses,
    agentIdentities: identities,
    agentRunCache: cache,
    now: _now,
  );
}

WorkspaceTabRecord _tab(
  String id, {
  WorkspaceTabKind kind = .terminal,
  Map<String, Object?> payload = const {},
}) => WorkspaceTabRecord(
  id: id,
  workspaceId: 'w',
  title: id,
  kind: kind,
  createdAt: _now,
  updatedAt: _now,
  payload: payload,
);

AgentStatusEntry _status(WorkspaceTabRecord tab, AgentStatusState state) =>
    AgentStatusEntry(
      terminalSessionId: tab.terminalSessionId,
      workspaceId: tab.workspaceId,
      tabId: tab.id,
      agentType: .codex,
      state: state,
      prompt: '',
      updatedAt: _now,
      stateStartedAt: _now,
    );
