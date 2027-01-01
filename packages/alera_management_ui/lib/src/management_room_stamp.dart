import 'package:alera_management/alera_management.dart';

import 'management_rooms_controller.dart';
import 'management_scroll_time.dart';

/// When a message was written, and the work it belongs to when that is known.
ManagementRowStamp? managementRoomStamp(
  ManagementRoomsController rooms,
  ManagementRoomMessage message,
) {
  final at = message.createdAt;
  if (at == null) return null;
  final target = message.target;
  final work = rooms.worker(
    message.assignmentId ?? (target != null && !target.bot ? target.id : null),
  );
  final task = message.workTitle ?? work?.title;
  return (
    at: at,
    task: task == null || task.isEmpty ? null : task,
    project: rooms.ofProject(message.projectId)?.name,
  );
}
