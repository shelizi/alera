import 'dart:async';

import 'package:alera/src/features/agent_status/application/agent_activity_controller.dart';
import 'package:alera/src/features/agent_status/domain/agent_activity.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:flutter/foundation.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workbench_tab_acknowledgements.g.dart';

/// The exact completion epoch a user viewed, by terminal session.
///
/// Kept as a provider rather than widget state so the sidebar row builder can
/// bucket unacked completions next to the tab strip that marks them read.
/// The Host keeps it for every window and device. With an older Host it lasts
/// only as long as this window, and a restored done status reads as unread.
@Riverpod(keepAlive: true)
class WorkbenchTabCompletionAcknowledgementsController
    extends _$WorkbenchTabCompletionAcknowledgementsController {
  @override
  Map<String, DateTime> build() {
    ref.listen(agentActivityControllerProvider, (_, entries) {
      final next = _withHost(state, entries);
      if (!mapEquals(next, state)) state = next;
    });
    return _withHost(const {}, ref.read(agentActivityControllerProvider));
  }

  static Map<String, DateTime> _withHost(
    Map<String, DateTime> known,
    Map<String, AgentActivityEntry>? entries,
  ) {
    final next = {...known};
    for (final entry in (entries ?? const {}).values) {
      final finishedAt = DateTime.fromMicrosecondsSinceEpoch(
        entry.finishedAt,
        isUtc: true,
      );
      // A completion newer than the list may already be acknowledged here.
      if (next[entry.sessionId]?.isAfter(finishedAt) ?? false) continue;
      if (entry.unread) {
        next.remove(entry.sessionId);
      } else {
        next[entry.sessionId] = finishedAt;
      }
    }
    return next;
  }

  void _tellHost(AgentActivityMark mark, AgentStatusEntry status) {
    unawaited(
      ref.read(agentActivityControllerProvider.notifier).mark(mark, [
        (
          tabId: status.tabId,
          finishedAt: status.stateStartedAt.microsecondsSinceEpoch,
        ),
      ]),
    );
  }

  /// Records that the user saw this exact completion. Only a done status can
  /// be acknowledged; repeat calls with the same epoch are no-ops.
  void acknowledge(AgentStatusEntry? status) {
    if (status?.state != AgentStatusState.done) {
      return;
    }
    if (state[status!.terminalSessionId] == status.stateStartedAt) {
      return;
    }
    state = <String, DateTime>{
      ...state,
      status.terminalSessionId: status.stateStartedAt,
    };
    _tellHost(AgentActivityMark.read, status);
  }

  /// Restores unread for this exact viewed completion, not a newer epoch.
  void markUnread(AgentStatusEntry? status) {
    if (!isCompletionAcknowledged(state, status)) return;
    state = <String, DateTime>{
      for (final entry in state.entries)
        if (entry.key != status!.terminalSessionId) entry.key: entry.value,
    };
    _tellHost(AgentActivityMark.unread, status!);
  }

  /// Drops acknowledgements for terminal sessions that no longer exist.
  void retainTerminalSessions(Set<String> openSessionIds) {
    // Tabs load one Workspace at a time, so the Host may know a session whose
    // tab is not here yet. It forgets the session itself when the tab goes.
    final terminalSessionIds = {
      ...openSessionIds,
      ...?ref
          .read(agentActivityControllerProvider)
          ?.values
          .map((entry) => entry.sessionId),
    };
    if (state.keys.every(terminalSessionIds.contains)) {
      return;
    }
    state = <String, DateTime>{
      for (final entry in state.entries)
        if (terminalSessionIds.contains(entry.key)) entry.key: entry.value,
    };
  }
}

/// Whether this exact completion epoch (`stateStartedAt`) has been viewed.
/// Only a done status can be acknowledged.
bool isCompletionAcknowledged(
  Map<String, DateTime> acknowledged,
  AgentStatusEntry? status,
) {
  if (status?.state != AgentStatusState.done) {
    return false;
  }
  return acknowledged[status!.terminalSessionId] == status.stateStartedAt;
}
