import 'package:alera_management/alera_management.dart';

import 'management_remote_hosts.dart';

/// A task for another computer while it is being written. It keeps the names,
/// because the computer may stop offering what was chosen.
class ManagementRemoteDraft {
  const ManagementRemoteDraft({
    required this.runtimeId,
    required this.hostName,
    required this.projectId,
    required this.projectName,
    this.workspaceId,
    this.profileId,
  });

  /// With only one worktree or Agent there is nothing to choose.
  factory ManagementRemoteDraft.of(
    ManagementRemoteHost host,
    ManagementRemoteProject project,
  ) => ManagementRemoteDraft(
    runtimeId: host.runtimeId,
    hostName: host.name,
    projectId: project.id,
    projectName: project.name,
    workspaceId: project.worktrees.singleOrNull?.id,
    profileId: host.profiles.singleOrNull?.id,
  );

  final String runtimeId;
  final String hostName;
  final String projectId;
  final String projectName;
  final String? workspaceId;
  final String? profileId;

  ManagementRemoteDraft choose({String? workspaceId, String? profileId}) =>
      ManagementRemoteDraft(
        runtimeId: runtimeId,
        hostName: hostName,
        projectId: projectId,
        projectName: projectName,
        workspaceId: workspaceId ?? this.workspaceId,
        profileId: profileId ?? this.profileId,
      );

  String get place => managementRemotePlace(hostName, projectName);

  /// What the group chat calls the project.
  String get room => 'peer:$runtimeId:$projectId';

  ManagementRemoteProject? _project(ManagementRemoteHost? host) =>
      host?.projects.where((project) => project.id == projectId).firstOrNull;

  List<ManagementRemoteWorktree> worktrees(ManagementRemoteHost? host) =>
      _project(host)?.worktrees ?? const [];

  /// Null when none was chosen, or when it is not offered any more.
  ManagementRemoteWorktree? worktree(ManagementRemoteHost? host) =>
      worktrees(host).where((tree) => tree.id == workspaceId).firstOrNull;

  ManagementRemoteProfile? profile(ManagementRemoteHost? host) =>
      host?.profiles.where((profile) => profile.id == profileId).firstOrNull;

  /// Why it cannot be sent, whatever else is chosen.
  String? problem(ManagementRemoteHost? host, {required bool files}) =>
      host == null
      ? 'This computer is not connected to the other one any more.'
      : host.problem ??
            (_project(host) == null
                ? 'The other computer does not offer this project any more.'
                : files && !host.supportsAttachments
                ? 'The other computer does not support receiving files yet. Update Alera there.'
                : null);

  /// Null until everything is chosen that is still offered.
  ManagementRemoteStart? start(ManagementRemoteHost? host) {
    final (tree, agent) = (worktree(host), profile(host));
    return tree == null || agent == null
        ? null
        : (
            runtimeId: runtimeId,
            projectId: projectId,
            workspaceId: tree.id,
            profileId: agent.id,
          );
  }
}

/// Whether [query] means the project [name] of the computer [host]. Both can
/// be written, such as `studio web`, and `studio/` means all of that computer.
bool managementMatchesRemote(String query, String host, String name) {
  final (wanted, on, of) = (
    query.trim().toLowerCase(),
    host.toLowerCase(),
    name.toLowerCase(),
  );
  if (of.contains(wanted) || on.contains(wanted)) return true;
  final slash = wanted.indexOf('/');
  if (slash >= 0 &&
      on.contains(wanted.substring(0, slash).trim()) &&
      of.contains(wanted.substring(slash + 1).trim())) {
    return true;
  }
  for (final gap in RegExp(r'\s+').allMatches(wanted)) {
    if (on.contains(wanted.substring(0, gap.start)) &&
        of.contains(wanted.substring(gap.end))) {
      return true;
    }
  }
  return false;
}
