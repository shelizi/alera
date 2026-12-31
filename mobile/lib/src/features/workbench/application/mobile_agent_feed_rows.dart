import 'package:alera_mobile/src/core/agent_descriptors.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera_shared/agent_preview_text.dart';
import 'package:alera_shared/terminal_tab_title.dart';

enum MobileAgentFeedGroup(final String label) {
  needsYou('Needs You'),
  working('Working'),
  finished('Finished'),
}

/// One Agent tab: what the Agent does now, or else its last finished turn.
class const MobileAgentFeedRow({
  required final MobileAgentFeedGroup group,
  required final WorkspaceSummary workspace,
  required final String projectName,
  required final String tabId,
  required final String agentType,
  required final String title,
  required final String text,

  /// Microseconds since 1970, or 0 when the Host did not say.
  required final int at,
  required final bool unread,
  required final bool interrupted,

  /// Null once the Agent has ended.
  final AgentPresenceSummary? presence,

  /// Null while the Host has no finished turn for this row.
  final MobileAgentActivity? entry,
}) {
  bool get clearable => group == MobileAgentFeedGroup.finished && entry != null;

  bool get wantsAttention => group == MobileAgentFeedGroup.needsYou || unread;

  bool get assigned =>
      entry != null &&
      entry!.assigned &&
      (presence == null || presence!.terminalSessionId == entry!.sessionId);

  /// What a person has seen after opening the tab.
  MobileAgentTurn get seenTurn => entry?.turn ?? (tabId: tabId, finishedAt: at);

  bool matches(List<String> terms) {
    if (terms.isEmpty) return true;
    final searched = '$projectName ${workspace.name} $title $agentType $text'
        .toLowerCase();
    return terms.every(searched.contains);
  }
}

/// Open questions first, then running Agents, then finished work, each with
/// the newest on top.
List<MobileAgentFeedRow> projectMobileAgentFeed({
  required Iterable<WorkspaceSummary> workspaces,
  required Iterable<ProjectSummary> projects,
  required Iterable<AgentPresenceSummary> presence,
  required Map<String, MobileAgentActivity> activity,
}) {
  final workspaceById = {
    for (final workspace in workspaces)
      if (!workspace.isArchived) workspace.id: workspace,
  };
  final projectNames = {
    for (final project in projects) project.id: project.name,
  };
  final live = <String>{};
  final rows = <MobileAgentFeedRow>[];
  for (final status in presence) {
    if (status.tabId.isEmpty || !live.add(status.tabId)) continue;
    final workspace = workspaceById[status.workspaceId];
    if (workspace == null) continue;
    final now = MobileAgentDashboardEntry(
      presence: status,
      workspace: workspace,
      projectName: projectNames[workspace.projectId] ?? workspace.projectId,
    );
    final group = switch (now.kind) {
      .waiting || .blocked => MobileAgentFeedGroup.needsYou,
      .working => MobileAgentFeedGroup.working,
      .interrupted || .done => MobileAgentFeedGroup.finished,
      // Recovered Agents without a Hook report have no turn result to put in the Feed.
      .unknown => null,
    };
    if (group == null) continue;
    final finished = group == MobileAgentFeedGroup.finished;
    final at = status.stateStartedMicroseconds;
    final known = activity[status.tabId];
    // The presence may be ahead of the list by a moment.
    final entry = known != null && (!finished || known.finishedAt >= at)
        ? known
        : null;
    if (finished && (entry?.cleared ?? false)) continue;
    final reported = status.lastAssistantMessage?.trim() ?? '';
    final title = shownTerminalTitle(known?.title.trim() ?? '');
    rows.add(
      MobileAgentFeedRow(
        group: group,
        workspace: workspace,
        projectName: now.projectName,
        tabId: status.tabId,
        agentType: status.agentType,
        title: title.isEmpty ? now.agentName : title,
        text: finished
            ? (reported.isEmpty ? now.goal : agentPreviewText(reported))
            : (now.goal.isEmpty ? now.progress : now.goal),
        at: at,
        unread: finished && entry == null
            ? now.completionRevision != null
            : entry?.unread ?? false,
        interrupted: now.kind == WorkspaceAgentGroupKind.interrupted,
        presence: status,
        entry: entry,
      ),
    );
  }
  for (final entry in activity.values) {
    final workspace = workspaceById[entry.workspaceId];
    if (workspace == null || entry.cleared || live.contains(entry.tabId)) {
      continue;
    }
    rows.add(
      MobileAgentFeedRow(
        group: MobileAgentFeedGroup.finished,
        workspace: workspace,
        projectName: projectNames[workspace.projectId] ?? workspace.projectId,
        tabId: entry.tabId,
        agentType: entry.agentType,
        title: entry.title.trim().isEmpty
            ? canonicalAgentDisplayNames[canonicalAgentId(entry.agentType)] ??
                  entry.agentType
            : shownTerminalTitle(entry.title),
        text: agentPreviewText(entry.preview),
        at: entry.finishedAt,
        unread: entry.unread,
        interrupted: entry.interrupted,
        entry: entry,
      ),
    );
  }
  return rows..sort((a, b) {
    final group = a.group.index.compareTo(b.group.index);
    if (group != 0) return group;
    final time = b.at.compareTo(a.at);
    return time != 0 ? time : a.tabId.compareTo(b.tabId);
  });
}
