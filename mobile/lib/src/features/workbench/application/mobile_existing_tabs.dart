import 'package:alera_mobile/src/core/agent_descriptors.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:logging/logging.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';

class const MobileExistingTabEntry({
  required final WorkspaceSummary workspace,
  required final WorkspaceTabSummary tab,
  required final String projectName,
  final AgentPresenceSummary? agent,
  final DateTime? activityAt,
}) {
  String get agentName => agent == null
      ? ''
      : canonicalAgentDisplayNames[canonicalAgentId(agent!.agentType)] ??
            agent!.agentType;

  String get searchDocument => [
    tab.displayTitle,
    tab.title,
    projectName,
    workspace.name,
    workspace.branch ?? '',
    agentName,
    agent?.agentType ?? '',
    tab.id,
    tab.terminalSessionId,
  ].join('\n');

  bool matches(String query) {
    final terms = MobileSearchIndex.terms(query);
    if (terms.isEmpty) return true;
    final text = searchDocument.toLowerCase();
    return terms.every(text.contains);
  }
}

class const MobileExistingTabsCatalog({
  required final List<MobileExistingTabEntry> entries,
  required final List<WorkspaceSummary> unavailableWorkspaces,
  required final int scannedWorkspaces,
  final Object? workspaceSource,
  final Object? terminalSource,
  final bool refreshing = false,
}) {
  MobileExistingTabsCatalog withSources(
    Object workspace,
    Object terminal, {
    bool refreshing = false,
  }) => MobileExistingTabsCatalog(
    entries: entries,
    unavailableWorkspaces: unavailableWorkspaces,
    scannedWorkspaces: scannedWorkspaces,
    workspaceSource: workspace,
    terminalSource: terminal,
    refreshing: refreshing,
  );
}

/// Read only existing, non-archived workspaces. Use a small worker pool to
/// avoid flooding the mobile websocket on hosts with many worktrees.
Future<MobileExistingTabsCatalog> loadMobileExistingTabs({
  required WorkspaceSidebarSnapshot snapshot,
  required Future<List<WorkspaceTabSummary>> Function(String workspaceId)
  listTabs,
  required bool Function() isCancelled,
  int concurrency = 4,
}) async {
  final logger = Logger('MobileExistingTabs');
  final workspaceById = {
    for (final workspace in snapshot.workspaces)
      if (!workspace.isArchived && workspace.status == 'active')
        workspace.id: workspace,
  };
  final workspaces = workspaceById.values.toList()
    ..sort((a, b) {
      final aCount = snapshot.terminalTabCountByWorkspaceId[a.id] ?? 0;
      final bCount = snapshot.terminalTabCountByWorkspaceId[b.id] ?? 0;
      final byCount = bCount.compareTo(aCount);
      return byCount != 0 ? byCount : a.id.compareTo(b.id);
    });
  final projectNames = {
    for (final project in snapshot.projects) project.id: project.name,
  };
  final presenceByIdentity = {
    for (final agent in snapshot.agentPresence)
      (agent.workspaceId, agent.tabId, agent.terminalSessionId): agent,
  };
  final entries = <MobileExistingTabEntry>[];
  final failures = <WorkspaceSummary>[];
  var next = 0;
  var scanned = 0;
  Future<void> worker() async {
    while (!isCancelled() && next < workspaces.length) {
      final workspace = workspaces[next++];
      try {
        final tabs = await listTabs(workspace.id);
        if (isCancelled()) return;
        for (final tab in tabs) {
          if (!tab.isTerminal ||
              tab.workspaceId != workspace.id ||
              tab.id.isEmpty ||
              tab.terminalSessionId.isEmpty ||
              tab.hasMalformedTransferEvidence) {
            continue;
          }
          final agent =
              presenceByIdentity[(workspace.id, tab.id, tab.terminalSessionId)];
          entries.add(
            MobileExistingTabEntry(
              workspace: workspace,
              tab: tab,
              projectName:
                  projectNames[workspace.projectId] ?? workspace.projectId,
              agent: agent,
              activityAt:
                  agent?.updatedAt ??
                  agent?.stateStartedAt ??
                  snapshot.activity[workspace.id] ??
                  workspace.updatedAt,
            ),
          );
        }
        scanned++;
      } on Object catch (error, stackTrace) {
        if (isCancelled()) return;
        logger.warning(
          'Could not list a workspace terminal catalog.',
          error,
          stackTrace,
        );
        failures.add(workspace);
      }
    }
  }

  await Future.wait(List.generate(concurrency.clamp(1, 4), (_) => worker()));
  if (isCancelled()) {
    throw StateError('Terminal catalog request cancelled.');
  }
  // During a transfer an inconsistent snapshot may contain two owners.
  // Omit both ambiguous results rather than selecting one arbitrarily.
  final tabCounts = <String, int>{};
  final sessionCounts = <String, int>{};
  for (final entry in entries) {
    final tab = entry.tab;
    tabCounts.update(tab.id, (n) => n + 1, ifAbsent: () => 1);
    sessionCounts.update(
      tab.terminalSessionId,
      (n) => n + 1,
      ifAbsent: () => 1,
    );
  }
  entries.removeWhere(
    (entry) =>
        tabCounts[entry.tab.id] != 1 ||
        sessionCounts[entry.tab.terminalSessionId] != 1,
  );
  entries.sort((a, b) {
    final aAt = a.activityAt;
    final bAt = b.activityAt;
    if (aAt != null && bAt == null) return -1;
    if (aAt == null && bAt != null) return 1;
    final byDate = aAt == null ? 0 : bAt!.compareTo(aAt);
    if (byDate != 0) return byDate;
    final byProject = a.projectName.compareTo(b.projectName);
    return byProject != 0 ? byProject : a.tab.id.compareTo(b.tab.id);
  });
  return MobileExistingTabsCatalog(
    entries: List.unmodifiable(entries),
    unavailableWorkspaces: List.unmodifiable(failures),
    scannedWorkspaces: scanned,
  );
}

/// Revalidate the catalog's observed identity immediately before navigation.
/// Never turn a stale search result into a different Tab or Workspace.
WorkspaceTabSummary requireExistingTab(
  Iterable<WorkspaceTabSummary> tabs,
  MobileExistingTabEntry entry,
) {
  final observed = entry.tab;
  final matches = tabs.where(
    (tab) =>
        tab.isTerminal &&
        tab.id == observed.id &&
        tab.workspaceId == entry.workspace.id &&
        tab.terminalSessionId == observed.terminalSessionId &&
        !tab.hasMalformedTransferEvidence &&
        tab.hasTransferEvidence == observed.hasTransferEvidence &&
        tab.observedTransferMutationId == observed.observedTransferMutationId,
  );
  if (matches.length != 1) {
    throw StateError(
      'Terminal changed or no longer exists. Refresh the catalog.',
    );
  }
  return matches.single;
}
