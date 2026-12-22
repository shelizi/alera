import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';

/// A local navigation bookmark, not an execution capability or cwd.
final class ManagementBotWorktree {
  const ManagementBotWorktree({
    required this.projectId,
    required this.workspaceId,
    required this.hostId,
    this.instanceId,
  });

  factory ManagementBotWorktree.fromWorkspace(Workspace workspace) =>
      ManagementBotWorktree(
        projectId: workspace.projectId,
        workspaceId: workspace.id,
        hostId: workspace.hostId,
        instanceId: workspace.instanceId,
      );

  final String projectId;
  final String workspaceId;
  final String hostId;
  final String? instanceId;

  static bool _validKey(Object? value) =>
      value is String && value.isNotEmpty && value.length <= 256;

  factory ManagementBotWorktree.fromJson(Object? input) {
    if (input is! Map ||
        !_validKey(input['projectId']) ||
        !_validKey(input['workspaceId']) ||
        !_validKey(input['hostId']) ||
        (input['instanceId'] != null && !_validKey(input['instanceId']))) {
      throw const FormatException('Invalid Bot worktree destination.');
    }
    return ManagementBotWorktree(
      projectId: input['projectId'] as String,
      workspaceId: input['workspaceId'] as String,
      hostId: input['hostId'] as String,
      instanceId: input['instanceId'] as String?,
    );
  }

  Map<String, Object> toJson() => {
    'projectId': projectId,
    'workspaceId': workspaceId,
    'hostId': hostId,
    'instanceId': ?instanceId,
  };

  bool matches(Workspace workspace) =>
      workspace.projectId == projectId &&
      workspace.id == workspaceId &&
      workspace.hostId == hostId &&
      workspace.instanceId == instanceId;
}

typedef ManagementBotWorktreeChoice = ({Project project, Workspace workspace});

/// The workbench itself selects by ID, so an ambiguous catalog cannot be
/// made safe by resolving only within a particular project's display group.
List<ManagementBotWorktreeChoice> managementBotWorktreeChoices(
  WorkbenchState state,
) {
  if (!state.bootstrapped) return const [];
  final projectCounts = <String, int>{};
  final workspaceCounts = <String, int>{};
  for (final project in state.projects) {
    projectCounts.update(project.id, (n) => n + 1, ifAbsent: () => 1);
  }
  for (final workspaces in state.workspacesByProject.values) {
    for (final workspace in workspaces) {
      workspaceCounts.update(workspace.id, (n) => n + 1, ifAbsent: () => 1);
    }
  }
  return [
    for (final project in state.projects)
      if (projectCounts[project.id] == 1)
        for (final workspace
            in state.workspacesByProject[project.id] ?? const [])
          if (workspace.projectId == project.id &&
              workspaceCounts[workspace.id] == 1 &&
              workspace.isActive &&
              !workspace.isArchived)
            (project: project, workspace: workspace),
  ];
}

ManagementBotWorktreeChoice? resolveManagementBotWorktree(
  List<ManagementBotWorktreeChoice> choices,
  ManagementBotWorktree target,
) {
  final matching = choices.where(
    (choice) =>
        choice.project.id == target.projectId &&
        target.matches(choice.workspace),
  );
  return matching.length == 1 ? matching.single : null;
}
