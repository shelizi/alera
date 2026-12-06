import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';

/// A preview is bound to exact registered workspace identities. New or moved
/// workspaces must not silently join a previously confirmed batch.
class ProjectSleepPlan {
  ProjectSleepPlan(Set<String> projectIds, List<WorkspaceSummary> workspaces)
    : projectIds = Set.unmodifiable(projectIds),
      targets = List.unmodifiable(
        workspaces.where(
          (workspace) =>
              projectIds.contains(workspace.projectId) &&
              workspace.status == 'active' &&
              !workspace.isArchived,
        ),
      );

  final Set<String> projectIds;
  final List<WorkspaceSummary> targets;

  Set<(String, String, String)> get identities => {
    for (final target in targets) (target.id, target.projectId, target.path),
  };

  bool matches(ProjectSleepPlan other) =>
      identities.length == other.identities.length &&
      identities.containsAll(other.identities);
}

typedef ProjectSleepResult = ({
  int confirmed,
  int total,
  String? unconfirmedWorkspace,
});

Future<ProjectSleepPlan> previewProjectSleep(
  MobileWorkspaceClient client,
  Set<String> projectIds,
) async {
  if (!client.supportsWorkspaceMutations || projectIds.isEmpty) {
    throw StateError('Project sleep is unavailable on this Host.');
  }
  return ProjectSleepPlan(projectIds, await client.listWorkspaces());
}

/// Sequential Host acknowledgements, not an atomic transaction. Never retry
/// an unknown outcome or silently move on after a failed sleep.
Future<ProjectSleepResult> executeProjectSleep(
  MobileWorkspaceClient client,
  ProjectSleepPlan plan, {
  required void Function(int confirmed, int total) onProgress,
}) async {
  final current = await previewProjectSleep(client, plan.projectIds);
  if (!plan.matches(current)) {
    throw StateError('Workspace membership changed. Review the batch again.');
  }
  var confirmed = 0;
  for (final workspace in plan.targets) {
    try {
      await client.sleepWorkspace(workspace.id);
    } on Object {
      return (
        confirmed: confirmed,
        total: plan.targets.length,
        unconfirmedWorkspace: workspace.name,
      );
    }
    confirmed++;
    onProgress(confirmed, plan.targets.length);
  }
  return (
    confirmed: confirmed,
    total: plan.targets.length,
    unconfirmedWorkspace: null,
  );
}
