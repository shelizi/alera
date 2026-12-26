import 'package:alera_mobile/src/core/agent_descriptors.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_activity_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_agent_feed.g.dart';

enum MobileAgentFeedGroup(final String label) {
  needsYou('Needs You'),
  finished('Finished'),
  working('Working'),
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

/// Open questions first, then finished work, then running Agents, each with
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
    };
    final finished = group == MobileAgentFeedGroup.finished;
    final at = status.stateStartedMicroseconds;
    final known = activity[status.tabId];
    // The presence may be ahead of the list by a moment.
    final entry = known != null && (!finished || known.finishedAt >= at)
        ? known
        : null;
    if (finished && (entry?.cleared ?? false)) continue;
    final reported = status.lastAssistantMessage?.trim() ?? '';
    final title = known?.title.trim() ?? '';
    rows.add(
      MobileAgentFeedRow(
        group: group,
        workspace: workspace,
        projectName: now.projectName,
        tabId: status.tabId,
        agentType: status.agentType,
        title: title.isEmpty ? now.agentName : title,
        text: finished
            ? (reported.isEmpty ? now.goal : reported)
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
            : entry.title,
        text: entry.preview,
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

/// Null with a Host that does not keep finished turns for phones.
@riverpod
List<MobileAgentFeedRow>? mobileAgentFeedRows(Ref ref, String hostId) {
  final activity = ref
      .watch(mobileAgentActivityControllerProvider(hostId))
      .value;
  final data = ref.watch(workspaceListControllerProvider(hostId)).value;
  if (activity == null || data == null) return null;
  return projectMobileAgentFeed(
    workspaces: data.workspaces,
    projects: data.projects,
    presence: data.agentPresence,
    activity: activity,
  );
}

/// How many Agents want attention, for the badge of the Agents page.
@riverpod
int mobileAgentAttentionCount(Ref ref, String hostId) =>
    ref
        .watch(mobileAgentFeedRowsProvider(hostId))
        ?.where((row) => row.wantsAttention)
        .length ??
    0;
