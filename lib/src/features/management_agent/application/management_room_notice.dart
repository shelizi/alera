import 'dart:convert';

import 'package:alera/src/features/agent_status/application/agent_status_notifications.dart';

enum ManagementRoomNoticeKind {
  /// The Agent did not start.
  failed,

  /// Its Terminal was closed before it reported.
  lost,

  /// A Bot put a choice into the group chat.
  question,

  /// The automatic turns of a Bot are nearly used up for today.
  wakesLow,

  /// They are all used up, so reports wait.
  wakesUsedUp,
}

/// What no Agent status reports, so the Host tells it by itself.
class const ManagementRoomNotice({
  required final ManagementRoomNoticeKind kind,
  required final String id,
  required final String title,
  required final String agentName,
  required final String projectName,
}) {
  /// Null for a kind that only a newer Host knows.
  static ManagementRoomNotice? fromEvent(Map<String, Object?> event) {
    String text(String key) => switch (event[key]) {
      final String value => value.trim(),
      _ => '',
    };
    final kind = ManagementRoomNoticeKind.values
        .where((kind) => kind.name == event['kind'])
        .firstOrNull;
    if (kind == null || text('id').isEmpty) return null;
    return ManagementRoomNotice(
      kind: kind,
      id: text('id'),
      title: text('title'),
      agentName: text('agentName'),
      projectName: text('projectName'),
    );
  }

  /// The same for a notice that is told twice.
  String get key => '${kind.name}:$id';
}

const _payloadKind = 'roomNotice';

AgentStatusNotification composeManagementRoomNotification(
  ManagementRoomNotice notice,
) {
  final agent = notice.agentName.isEmpty ? 'Agent' : notice.agentName;
  final body = [
    notice.projectName,
    notice.title,
  ].where((part) => part.isNotEmpty).join(' · ');
  return AgentStatusNotification(
    id: _notificationId(notice.key),
    title: switch (notice.kind) {
      .failed => '$agent did not start',
      .lost => '$agent stopped without a report',
      .question => '$agent asks you to choose',
      .wakesLow => '$agent is close to its limit for today',
      .wakesUsedUp => '$agent reached its limit for today',
    },
    body: body.isEmpty ? 'Open the group chat' : body,
    payload: jsonEncode({'kind': _payloadKind, 'id': notice.id}),
  );
}

/// Notifications of every kind reach every listener.
bool isManagementRoomNotification(String payload) {
  try {
    return switch (jsonDecode(payload)) {
      {'kind': _payloadKind} => true,
      _ => false,
    };
  } on FormatException {
    return false;
  }
}

int _notificationId(String value) {
  var hash = 0x811c9dc5;
  for (final codeUnit in value.codeUnits) {
    hash ^= codeUnit;
    hash = (hash * 0x01000193) & 0x7fffffff;
  }
  return hash == 0 ? 1 : hash;
}
