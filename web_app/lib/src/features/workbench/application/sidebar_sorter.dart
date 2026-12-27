import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_agents.dart';

/// Orders projects and workspaces as the view options ask, like the desktop.
class SidebarSorter({
  required final MobileViewPrefs prefs,
  required final Map<String, DateTime> lastUsed,
  required final DateTime now,
  required final bool Function(WorkspaceSummary workspace) hasTerminals,
  required final List<SidebarAgent> Function(String workspaceId) agentsOf,
}) {
  late final _manualPositions = manualSidebarPositions(prefs.workspaceOrder);
  final _ranks = <String, MobileAgentActivityRank?>{};

  DateTime _lastUsed(WorkspaceSummary workspace) =>
      _later(lastUsed[workspace.id], workspace.updatedAt);

  static DateTime _later(DateTime? a, DateTime? b) {
    final first = a ?? DateTime.utc(0);
    return b != null && b.isAfter(first) ? b : first;
  }

  MobileAgentActivityRank? _rank(WorkspaceSummary workspace) =>
      _ranks.putIfAbsent(
        workspace.id,
        () => hasTerminals(workspace)
            ? mobileAgentActivityRank(
                attention: mobileWorkspaceAttention(
                  workspaceId: workspace.id,
                  statuses: agentsOf(workspace.id).map((it) => it.presence),
                  now: now,
                ),
                fallback:
                    lastUsed[workspace.id] ??
                    workspace.updatedAt ??
                    DateTime.utc(0),
              )
            : null,
      );

  MobileAgentActivityRank? bestRank(Iterable<WorkspaceSummary> workspaces) =>
      workspaces.fold(
        null,
        (best, workspace) =>
            bestMobileAgentActivityRank(best, _rank(workspace)),
      );

  /// [mainFirst] keeps the main workspace on top when sorting by last use,
  /// which only makes sense within one project.
  List<WorkspaceSummary> workspaces(
    List<WorkspaceSummary> unsorted, {
    bool mainFirst = true,
  }) {
    int main(WorkspaceSummary a, WorkspaceSummary b) =>
        a.isMain == b.isMain ? 0 : (a.isMain ? -1 : 1);
    final ranks = prefs.workspaceSort == .activity
        ? aggregateMobileAgentActivityBySubtree(
            workspaces: unsorted.map(
              (it) => (id: it.id, parentId: it.parentWorkspaceId),
            ),
            directActivityByWorkspaceId: {
              for (final workspace in unsorted) workspace.id: _rank(workspace),
            },
          )
        : const <String, MobileAgentActivityRank?>{};
    return [...unsorted]..sort((a, b) {
      final first = switch (prefs.workspaceSort) {
        .name => main(a, b),
        .recent => mainFirst ? main(a, b) : 0,
        .activity || .manual => 0,
      };
      if (first != 0) return first;
      final order = switch (prefs.workspaceSort) {
        .name => a.name.toLowerCase().compareTo(b.name.toLowerCase()),
        .recent => _lastUsed(b).compareTo(_lastUsed(a)),
        .activity => compareMobileAgentActivity(
          leftActivity: ranks[a.id],
          leftName: a.name,
          rightActivity: ranks[b.id],
          rightName: b.name,
        ),
        .manual => compareManualSidebarItems(
          a.id,
          b.id,
          a.name,
          b.name,
          _manualPositions,
        ),
      };
      return order != 0 ? order : a.id.compareTo(b.id);
    });
  }

  List<ProjectSummary> projects(
    List<ProjectSummary> unsorted, {
    required List<WorkspaceSummary> Function(ProjectSummary project) shown,
  }) {
    final positions = manualSidebarPositions(prefs.projectOrder);
    final used = {
      if (prefs.projectSort == .recent)
        for (final project in unsorted)
          project.id: shown(project).fold(
            _later(project.updatedAt, null),
            (latest, it) => _later(latest, _lastUsed(it)),
          ),
    };
    final ranks = {
      if (prefs.projectSort == .activity)
        for (final project in unsorted) project.id: bestRank(shown(project)),
    };
    return [...unsorted]..sort((a, b) {
      final order = switch (prefs.projectSort) {
        .name => a.name.toLowerCase().compareTo(b.name.toLowerCase()),
        .recent => used[b.id]!.compareTo(used[a.id]!),
        .activity => compareMobileAgentActivity(
          leftActivity: ranks[a.id],
          leftName: a.name,
          rightActivity: ranks[b.id],
          rightName: b.name,
        ),
        .manual => compareManualSidebarItems(
          a.id,
          b.id,
          a.name,
          b.name,
          positions,
        ),
      };
      return order != 0 ? order : a.id.compareTo(b.id);
    });
  }
}
