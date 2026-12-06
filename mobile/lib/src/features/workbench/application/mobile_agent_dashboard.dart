import 'package:alera_mobile/src/core/agent_descriptors.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';

class const MobileAgentDashboardEntry({
  required final AgentPresenceSummary presence,
  required final WorkspaceSummary workspace,
  required final String projectName,
}) {
  String get agentName =>
      canonicalAgentDisplayNames[canonicalAgentId(presence.agentType)] ??
      presence.agentType;

  String get searchDocument => <String>[
    projectName,
    workspace.name,
    workspace.branch ?? '',
    agentName,
    presence.agentType,
    presence.state,
    if (presence.interrupted == true) 'interrupted',
    presence.prompt,
    presence.lastAssistantMessage ?? '',
    presence.contextOverview?.goal ?? '',
    presence.contextOverview?.currentFocus ?? '',
    presence.contextOverview?.overallSummary ?? '',
    presence.contextOverview?.reportSummary ?? '',
  ].join('\n');

  bool matches(List<String> terms) {
    if (terms.isEmpty) return true;
    final searchable = searchDocument.toLowerCase();
    return terms.every(searchable.contains);
  }
}

class const MobileAgentDashboardGroup({
  required final WorkspaceAgentGroupKind kind,
  required final List<MobileAgentDashboardEntry> entries,
});

/// Projects one authenticated Host snapshot across its projects. No new RPCs
/// or terminal ownership changes are needed.
List<MobileAgentDashboardGroup> buildMobileAgentDashboard({
  required Iterable<WorkspaceSummary> workspaces,
  required Iterable<ProjectSummary> projects,
  required Iterable<AgentPresenceSummary> presence,
  String query = '',
}) {
  return MobileAgentDashboardIndex(
    workspaces: workspaces,
    projects: projects,
    presence: presence,
  ).search(query);
}

/// Group and sort once per confirmed snapshot. Search keeps the original
/// urgency and recency order without rebuilding the projection per keystroke.
class MobileAgentDashboardIndex {
  MobileAgentDashboardIndex({
    required Iterable<WorkspaceSummary> workspaces,
    required Iterable<ProjectSummary> projects,
    required Iterable<AgentPresenceSummary> presence,
  }) : _groups = _prepareDashboard(
         workspaces: workspaces,
         projects: projects,
         presence: presence,
       ) {
    _kindByEntry = {
      for (final group in _groups)
        for (final entry in group.entries) entry: group.kind,
    };
    index = MobileSearchIndex(
      _kindByEntry.keys,
      (entry) => entry.searchDocument,
    );
  }
  final List<MobileAgentDashboardGroup> _groups;
  late final Map<MobileAgentDashboardEntry, WorkspaceAgentGroupKind>
  _kindByEntry;
  late final MobileSearchIndex<MobileAgentDashboardEntry> index;

  List<MobileAgentDashboardGroup> search(String query) {
    if (MobileSearchIndex.terms(query).isEmpty) return _groups;
    final matching = index.search(query);
    final byKind = <WorkspaceAgentGroupKind, List<MobileAgentDashboardEntry>>{};
    for (final entry in matching) {
      byKind.putIfAbsent(_kindByEntry[entry]!, () => []).add(entry);
    }
    return [
      for (final kind in WorkspaceAgentGroupKind.values)
        if (byKind[kind] case final entries?)
          MobileAgentDashboardGroup(
            kind: kind,
            entries: List.unmodifiable(entries),
          ),
    ];
  }
}

List<MobileAgentDashboardGroup> _prepareDashboard({
  required Iterable<WorkspaceSummary> workspaces,
  required Iterable<ProjectSummary> projects,
  required Iterable<AgentPresenceSummary> presence,
}) {
  final workspaceById = <String, WorkspaceSummary>{
    for (final workspace in workspaces)
      if (!workspace.isArchived) workspace.id: workspace,
  };
  final projectById = <String, String>{
    for (final project in projects) project.id: project.name,
  };
  final sorted = presence.toList()
    ..sort((left, right) {
      final leftAt = left.updatedAt ?? left.stateStartedAt;
      final rightAt = right.updatedAt ?? right.stateStartedAt;
      if (leftAt != null && rightAt == null) return -1;
      if (leftAt == null && rightAt != null) return 1;
      final byDate = leftAt == null ? 0 : rightAt!.compareTo(leftAt);
      if (byDate != 0) return byDate;
      return left.terminalSessionId.compareTo(right.terminalSessionId);
    });
  final entries = <String, MobileAgentDashboardEntry>{};
  for (final status in sorted) {
    final workspace = workspaceById[status.workspaceId];
    if (workspace == null ||
        status.tabId.isEmpty ||
        status.terminalSessionId.isEmpty ||
        entries.containsKey(status.terminalSessionId)) {
      continue;
    }
    entries[status.terminalSessionId] = MobileAgentDashboardEntry(
      presence: status,
      workspace: workspace,
      projectName: projectById[workspace.projectId] ?? workspace.projectId,
    );
  }
  return [
    for (final group in groupWorkspaceAgentRuns(
      entries.values.map((entry) => entry.presence).toList(growable: false),
    ))
      MobileAgentDashboardGroup(
        kind: group.kind,
        entries: List<MobileAgentDashboardEntry>.unmodifiable([
          for (final run in group.runs) entries[run.terminalSessionId]!,
        ]),
      ),
  ];
}
