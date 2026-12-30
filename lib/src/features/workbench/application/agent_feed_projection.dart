import 'package:alera/src/features/agent_status/application/agent_activity_controller.dart';
import 'package:alera/src/features/agent_status/domain/agent_activity.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/global_agent_live_projection.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_tab_acknowledgements.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'agent_feed_projection.g.dart';

/// Enum order is display order: what waits for the user comes first, then
/// running Agents, then finished work.
enum AgentFeedGroup(final String label) {
  needsYou('Needs You'),
  working('Working'),
  finished('Finished'),
  unknown('Status unknown'),
}

/// One Agent tab. [entry] is what the Host keeps of its last finished turn,
/// which may be older than what the Agent does now.
class const AgentFeedRow({
  required final AgentFeedGroup group,
  required final Project project,
  required final Workspace workspace,
  required final WorkspaceTabRecord tab,
  required final AgentType agentType,
  required final DateTime at,
  required final String text,
  required final bool unread,
  required final bool interrupted,
  final AgentActivityEntry? entry,
}) {
  /// Finished turns can be cleared. A question must not be hidden unanswered.
  bool get clearable => group == AgentFeedGroup.finished && entry != null;

  bool get wantsAttention => group == AgentFeedGroup.needsYou || unread;

  bool matches(List<String> terms) {
    if (terms.isEmpty) return true;
    final searched =
        '${project.name} ${workspace.name} ${tab.title} '
                '${agentDisplayName(agentType)} $text'
            .toLowerCase();
    return terms.every(searched.contains);
  }
}

typedef AgentFeedInventory = ({
  List<Project> projects,
  Map<String, List<Workspace>> workspaces,
  Map<String, List<WorkspaceTabRecord>> tabs,
});

/// Newest first in each group. Agents that ended are listed from what the Host
/// kept, and never as running.
List<AgentFeedRow> projectAgentFeed({
  required AgentFeedInventory inventory,
  required Iterable<GlobalAgentLiveRow> live,
  required Map<String, AgentActivityEntry> activity,
  required Map<String, DateTime> acknowledged,
}) {
  final liveByTab = {for (final row in live) row.tab.id: row};
  final rows = <AgentFeedRow>[];
  for (final project in inventory.projects) {
    for (final workspace in inventory.workspaces[project.id] ?? const []) {
      if (!workspace.isActive) continue;
      for (final tab in inventory.tabs[workspace.id] ?? const []) {
        final entry = activity[tab.id];
        final now = liveByTab[tab.id];
        if (now == null) {
          if (entry == null || entry.cleared) continue;
          rows.add(
            AgentFeedRow(
              group: AgentFeedGroup.finished,
              project: project,
              workspace: workspace,
              tab: tab,
              agentType: entry.agentType,
              at: _time(entry.finishedAt),
              text: entry.preview,
              unread: entry.unread,
              interrupted: entry.interrupted,
              entry: entry,
            ),
          );
          continue;
        }
        final status = now.status;
        final group = switch (GlobalAgentDashboardGroup.forStatus(status)) {
          GlobalAgentDashboardGroup.blocked ||
          GlobalAgentDashboardGroup.waiting => AgentFeedGroup.needsYou,
          GlobalAgentDashboardGroup.working => AgentFeedGroup.working,
          GlobalAgentDashboardGroup.interrupted ||
          GlobalAgentDashboardGroup.done => AgentFeedGroup.finished,
          GlobalAgentDashboardGroup.unknown => AgentFeedGroup.unknown,
        };
        final finished = group == AgentFeedGroup.finished;
        // The status may be ahead of the list by a moment.
        final current =
            entry != null &&
            entry.finishedAt >= status.stateStartedAt.microsecondsSinceEpoch;
        if (finished && current && entry.cleared) continue;
        final reported = status.lastAssistantMessage?.trim() ?? '';
        rows.add(
          AgentFeedRow(
            group: group,
            project: project,
            workspace: workspace,
            tab: tab,
            agentType: status.agentType,
            at: status.stateStartedAt,
            text: finished
                ? (reported.isEmpty ? now.goal : reported)
                : (now.goal.isEmpty ? now.progress : now.goal),
            unread: finished && !current
                ? status.interrupted != true &&
                      status.state == AgentStatusState.done &&
                      !isCompletionAcknowledged(acknowledged, status)
                : entry?.unread ?? false,
            interrupted: status.interrupted == true,
            entry: finished && !current ? null : entry,
          ),
        );
      }
    }
  }
  return rows..sort((a, b) {
    final group = a.group.index.compareTo(b.group.index);
    if (group != 0) return group;
    final time = b.at.compareTo(a.at);
    return time != 0 ? time : a.tab.id.compareTo(b.tab.id);
  });
}

DateTime _time(int microseconds) =>
    DateTime.fromMicrosecondsSinceEpoch(microseconds, isUtc: true);

/// Null while the Host keeps no activity.
@riverpod
List<AgentFeedRow>? agentFeedRows(Ref ref) {
  final activity = ref.watch(agentActivityControllerProvider);
  if (activity == null) return null;
  return projectAgentFeed(
    inventory: ref.watch(
      workbenchControllerProvider.select(
        (state) => (
          projects: state.projects,
          workspaces: state.workspacesByProject,
          tabs: state.tabsByWorkspace,
        ),
      ),
    ),
    live: ref.watch(globalAgentLiveRowsProvider),
    activity: activity,
    acknowledged: ref.watch(
      workbenchTabCompletionAcknowledgementsControllerProvider,
    ),
  );
}

/// How many Agents wait for the user or have a result nobody has seen.
@riverpod
int agentFeedAttentionCount(Ref ref) =>
    ref
        .watch(agentFeedRowsProvider)
        ?.where((row) => row.wantsAttention)
        .length ??
    0;

/// Whether the Agents page shows its status columns instead of the list. Kept
/// while the page is closed; without a list from the Host it always does.
@Riverpod(keepAlive: true)
class GlobalAgentBoardView extends _$GlobalAgentBoardView {
  @override
  bool build() => false;

  void toggle() => state = !state;
}
