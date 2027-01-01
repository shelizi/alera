import 'dart:convert';
import 'dart:ui';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';

part 'agent_status_notification_grouping.dart';

typedef AgentStatusNotificationSelectionHandler = void Function(String payload);

abstract interface class AgentStatusNotificationPresenter {
  Future<void> initialize({
    required AgentStatusNotificationSelectionHandler onSelected,
  });

  Future<void> show(AgentStatusNotification notification);
}

class const AgentStatusNotification({
  required final int id,
  required final String title,
  required final String body,
  required final String payload,
});

class const AgentStatusNotificationPayload({
  required final String terminalSessionId,
  required final String workspaceId,
  required final String tabId,
  required final AgentType agentType,
  required final AgentStatusState state,
}) {
  String encode() => jsonEncode(<String, String>{
    'terminalSessionId': terminalSessionId,
    'workspaceId': workspaceId,
    'tabId': tabId,
    'agentType': agentType.key,
    'state': state.key,
  });
}

AgentStatusNotificationPayload? decodeAgentStatusNotificationPayload(
  String? payload,
) {
  if (payload == null || payload.trim().isEmpty) {
    return null;
  }
  try {
    final decoded = jsonDecode(payload);
    if (decoded is! Map) {
      return null;
    }
    final record = Map<String, Object?>.from(decoded);
    final terminalSessionId = _requiredString(record['terminalSessionId']);
    final workspaceId = _requiredString(record['workspaceId']);
    final tabId = _requiredString(record['tabId']);
    final agentType = _agentType(record['agentType']);
    final state = _state(record['state']);
    if (terminalSessionId == null ||
        workspaceId == null ||
        tabId == null ||
        agentType == null ||
        state == null) {
      return null;
    }
    return AgentStatusNotificationPayload(
      terminalSessionId: terminalSessionId,
      workspaceId: workspaceId,
      tabId: tabId,
      agentType: agentType,
      state: state,
    );
  } catch (_) {
    return null;
  }
}

/// How long the same terminal must stay quiet before the same state notifies
/// again.
///
/// Agents re-enter `waiting` once per approval and `done` once per turn, and
/// the runtime snapshot can restate a transition the local hook already
/// reported, so without a floor a single task turns into a column of
/// notifications.
const Duration agentStatusNotificationCooldown = Duration(seconds: 60);

class AgentStatusNotificationTracker({
  required final DateTime Function() now,
  required this.notifiableFrom,
  final Duration cooldown = agentStatusNotificationCooldown,
}) {
  /// States that started before this are what the runtime was already holding
  /// when the coordinator came up, not events the user just caused.
  final DateTime notifiableFrom;

  /// Last delivery per terminal session and state. The state start time is
  /// deliberately absent from the key: the local hook path and the runtime
  /// snapshot time the same transition differently, and an agent that flaps
  /// `done -> working -> done` restamps it on every bounce.
  final Map<(String, AgentStatusState), DateTime> _lastNotifiedAt =
      <(String, AgentStatusState), DateTime>{};

  List<AgentStatusEntry> pendingNotifications({
    required Map<String, AgentStatusEntry>? previous,
    required Map<String, AgentStatusEntry> next,
    required bool includeFinished,
    bool Function(AgentStatusEntry)? isEnabled,
  }) {
    final deliveredAt = now();
    _forgetClosedSessions(next, isEnabled);
    final pending = <AgentStatusEntry>[];
    for (final entry in next.values) {
      final prior = previous?[entry.terminalSessionId];
      // Controllers retain identical objects for unaffected sessions. Skip
      // them before consulting settings or cooldown state.
      if (identical(prior, entry)) continue;
      if (!_isNotifiableState(entry.state, includeFinished: includeFinished)) {
        continue;
      }
      if (entry.stateStartedAt.isBefore(notifiableFrom)) {
        continue;
      }
      if (prior != null &&
          prior.state == entry.state &&
          prior.stateStartedAt == entry.stateStartedAt) {
        continue;
      }
      // An agent that only opened its conversation again finished nothing.
      if ((prior == null || prior.state == AgentStatusState.done) &&
          entry.state == AgentStatusState.done &&
          entry.prompt.isEmpty &&
          (entry.lastAssistantMessage ?? '').isEmpty) {
        continue;
      }
      if (isEnabled != null && !isEnabled(entry)) continue;
      final key = (entry.terminalSessionId, entry.state);
      if (_lastNotifiedAt[key] case final previousDelivery?) {
        if (deliveredAt.difference(previousDelivery) < cooldown) {
          continue;
        }
      }
      _lastNotifiedAt[key] = deliveredAt;
      pending.add(entry);
    }
    return pending;
  }

  /// Forget closed and disabled sessions, as if the incoming snapshot had
  /// been filtered first, without constructing a filtered map on every hook.
  void _forgetClosedSessions(
    Map<String, AgentStatusEntry> next,
    bool Function(AgentStatusEntry)? isEnabled,
  ) {
    _lastNotifiedAt.removeWhere((key, _) {
      final entry = next[key.$1];
      return entry == null || (isEnabled != null && !isEnabled(entry));
    });
  }
}

AgentStatusNotification? composeAgentStatusNotification({
  required AgentStatusEntry entry,
  required bool includeFinished,
  String? projectName,
  String? workspaceName,
  String? tabTitle,
  AleraLocalizations words = const AleraLocalizations(Locale('en')),
}) {
  if (!_isNotifiableState(entry.state, includeFinished: includeFinished)) {
    return null;
  }
  final agent = _agentLabel(entry.agentType);
  final title = switch (entry.state) {
    AgentStatusState.waiting ||
    AgentStatusState.blocked => words.translateTemplate(
      '{name} needs attention',
      <String, String>{'name': agent},
    ),
    AgentStatusState.done => words.translateTemplate(
      '{name} finished',
      <String, String>{'name': agent},
    ),
    // coverage:ignore-start
    // _isNotifiableState excludes working and unknown entries before compose.
    AgentStatusState.working || AgentStatusState.unknown => agent,
    // coverage:ignore-end
  };
  final body = _notificationLocationBody(
    projectName: projectName,
    workspaceName: workspaceName,
    tabTitle: tabTitle,
    words: words,
  );
  return AgentStatusNotification(
    id: _notificationId(entry),
    title: title,
    body: body,
    payload: _encodePayload(entry),
  );
}

String _agentLabel(AgentType agentType) {
  return agentDisplayName(agentType);
}

String _encodePayload(AgentStatusEntry entry) {
  return AgentStatusNotificationPayload(
    terminalSessionId: entry.terminalSessionId,
    workspaceId: entry.workspaceId,
    tabId: entry.tabId,
    agentType: entry.agentType,
    state: entry.state,
  ).encode();
}

bool _isNotifiableState(
  AgentStatusState state, {
  required bool includeFinished,
}) {
  return switch (state) {
    AgentStatusState.waiting || AgentStatusState.blocked => true,
    AgentStatusState.done => includeFinished,
    AgentStatusState.working || AgentStatusState.unknown => false,
  };
}

String _notificationKey(AgentStatusEntry entry) {
  return [
    entry.terminalSessionId,
    entry.state.key,
    entry.stateStartedAt.toIso8601String(),
  ].join('|');
}

int _notificationId(AgentStatusEntry entry) {
  return _fnv1a(_notificationKey(entry));
}

int _fnv1a(String value) {
  var hash = 0x811c9dc5;
  for (final codeUnit in value.codeUnits) {
    hash ^= codeUnit;
    hash = (hash * 0x01000193) & 0x7fffffff;
  }
  return hash == 0 ? 1 : hash;
}

String _notificationLocationBody({
  required AleraLocalizations words,
  String? projectName,
  String? workspaceName,
  String? tabTitle,
}) {
  final project = projectName?.trim() ?? '';
  final workspace = workspaceName?.trim() ?? '';
  // A workspace named after its project reads as "Workspace alera in alera".
  if (workspace.isNotEmpty &&
      project.isNotEmpty &&
      workspace.toLowerCase() != project.toLowerCase()) {
    return words.translateTemplate(
      'Workspace {workspace} in {project}',
      <String, String>{'workspace': workspace, 'project': project},
    );
  }
  if (workspace.isNotEmpty) {
    return words.translateTemplate('Workspace {workspace}', <String, String>{
      'workspace': workspace,
    });
  }
  final tab = tabTitle?.trim() ?? '';
  if (tab.isNotEmpty) {
    return words.translateTemplate('Terminal {tab}', <String, String>{
      'tab': tab,
    });
  }
  return words.translate('Open Alera');
}

String? _requiredString(Object? value) {
  if (value is! String) {
    return null;
  }
  final trimmed = value.trim();
  return trimmed.isEmpty ? null : trimmed;
}

AgentType? _agentType(Object? value) {
  for (final type in AgentType.values) {
    if (type.key == value) {
      return type;
    }
  }
  return null;
}

AgentStatusState? _state(Object? value) {
  for (final state in AgentStatusState.values) {
    if (state.key == value) {
      return state;
    }
  }
  return null;
}
