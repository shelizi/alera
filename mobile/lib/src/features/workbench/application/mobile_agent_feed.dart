import 'package:alera_mobile/src/features/workbench/application/mobile_agent_activity_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_feed_rows.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

export 'package:alera_mobile/src/features/workbench/application/mobile_agent_feed_rows.dart';

part 'mobile_agent_feed.g.dart';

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
