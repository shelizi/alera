import 'package:alera_management/alera_management.dart';
import 'package:flutter/widgets.dart';

import 'management_localizations.dart';

/// Where an open todo stands and how long it was not changed, in one line.
String? managementTodoNote(
  BuildContext context,
  ManagementLeadTodo todo, [
  DateTime? now,
]) {
  if (todo.status == .completed) return null;
  final work = todo.waitTitle ?? todo.waitForAssignmentId;
  final standing = switch (todo.standing) {
    'waitingWork' => managementText(context, 'Waiting for: {title}', {
      'title': work ?? '',
    }),
    'waitingUser' => managementText(context, 'Waiting for you'),
    'inProgress' => managementText(context, 'In progress'),
    'ready' => managementText(context, 'Ready to start'),
    _ when work != null => managementText(
      context,
      todo.isWaiting ? 'Waiting for: {title}' : 'Ready: {title}',
      {'title': work},
    ),
    _ => null,
  };
  final updated = todo.updatedAt;
  if (updated == null) return standing;
  final idle = (now ?? DateTime.now()).difference(updated);
  final age = switch (idle) {
    _ when idle.inHours >= 48 => managementText(
      context,
      'No update for {count}d',
      {'count': '${idle.inDays}'},
    ),
    _ when idle.inMinutes >= 60 => managementText(
      context,
      'No update for {count}h',
      {'count': '${idle.inHours}'},
    ),
    _ => managementText(context, 'No update for {count}m', {
      'count': '${idle.inMinutes < 0 ? 0 : idle.inMinutes}',
    }),
  };
  return standing == null ? age : '$standing · $age';
}
