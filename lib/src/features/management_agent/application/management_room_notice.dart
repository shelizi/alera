import 'dart:convert';
import 'dart:ui';

import 'package:alera/src/app/localization/alera_localizations.dart';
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

  /// An external Agent did not claim its work after it was woken.
  externalWaiting,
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

  /// The work an `externalWaiting` notice is about: its ID is the work and
  /// the number of the wake.
  String? get work => kind == ManagementRoomNoticeKind.externalWaiting
      ? id.substring(
          0,
          id.lastIndexOf(':') < 0 ? id.length : id.lastIndexOf(':'),
        )
      : null;

  /// The same for a notice that is told twice.
  String get key => '${kind.name}:$id';
}

const _payloadKind = 'roomNotice';

AgentStatusNotification composeManagementRoomNotification(
  ManagementRoomNotice notice, [
  AleraLocalizations words = const AleraLocalizations(Locale('en')),
]) {
  final agent = notice.agentName.isEmpty ? 'Agent' : notice.agentName;
  String named(String template) =>
      words.translateTemplate(template, <String, String>{'name': agent});
  final body = [
    notice.projectName,
    notice.title,
  ].where((part) => part.isNotEmpty).join(' · ');
  return AgentStatusNotification(
    id: _notificationId(notice.key),
    title: switch (notice.kind) {
      .failed => named('{name} did not start'),
      .lost => named('{name} stopped without a report'),
      .question => named('{name} asks you to choose'),
      .wakesLow => named('{name} is close to its limit for today'),
      .wakesUsedUp => named('{name} reached its limit for today'),
      .externalWaiting => named('{name} has not claimed its work'),
    },
    body: notice.work != null
        ? <String>[
            words.translate(
              'Look in the Dot chat whether it waits for your approval.',
            ),
            if (body.isNotEmpty) body,
          ].join(' ')
        : body.isEmpty
        ? words.translate('Open the group chat')
        : body,
    payload: jsonEncode({
      'kind': _payloadKind,
      'id': notice.id,
      'work': ?notice.work,
    }),
  );
}

/// The work a selected notification leads to, if it names one.
String? managementRoomNotificationWork(String payload) {
  try {
    return switch (jsonDecode(payload)) {
      {'kind': _payloadKind, 'work': final String work} => work,
      _ => null,
    };
  } on FormatException {
    return null;
  }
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
