import 'package:alera_management/alera_management.dart';

import 'management_composer_editor.dart';
import 'management_rooms_controller.dart';

/// What a place means for the message being written.
typedef ManagementRoomPlaceChoice = ({
  /// Becomes the recipient.
  ManagementRoomTarget? target,

  /// What the message will be about.
  ManagementRoom? project,

  /// Where the new Agent starts.
  String? startIn,
  String hint,
  String name,
});

/// An Agent that can be written to becomes the recipient. Everything else
/// chooses its project, and a worktree is also where a new Agent [starts].
/// Null when the group chat does not know the place.
ManagementRoomPlaceChoice? managementRoomPlaceChoice(
  ManagementRoomsController rooms,
  ManagementRoomPlace place, {
  required ManagementRoomTarget? target,
  required bool starts,
}) {
  if (place.tabId case final tab?) {
    for (final target in rooms.targets) {
      final worker = target.bot ? null : rooms.worker(target.id);
      if (worker?.tabId == tab && worker!.workspaceId == place.workspaceId) {
        return (
          target: target,
          project: null,
          startIn: null,
          hint: 'Drop to write to {name}',
          name: target.name,
        );
      }
    }
  }
  final project = rooms.ofProject(place.projectId);
  if (project == null) return null;
  if (!starts && target != null && !target.bot) {
    return (
      target: null,
      project: null,
      startIn: null,
      hint: '{name} stays in the project of its work',
      name: target.name,
    );
  }
  final worktree = starts
      ? rooms.startWorktrees
            .where((item) => item.id == place.workspaceId && !item.busy)
            .firstOrNull
      : null;
  return (
    target: null,
    project: project,
    startIn: worktree?.id,
    hint: worktree == null
        ? 'Drop to write about {name}'
        : 'Drop to start in {name}',
    name: worktree == null
        ? project.name
        : '${project.name} / ${worktree.name}',
  );
}
