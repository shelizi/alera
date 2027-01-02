import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/workbench/application/terminal_agent_identity.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';

/// One open Agent tab. It stays listed while its Agent reports nothing, for
/// example after a restart; [status] is null then and no counter includes it.
class WorkspaceAgentRun {
  WorkspaceAgentRun({required this.tab, required AgentStatusEntry this.status})
    : agentType = status.agentType;

  const WorkspaceAgentRun.withoutStatus({
    required this.tab,
    required this.agentType,
  }) : status = null;

  final WorkspaceTabRecord tab;
  final AgentStatusEntry? status;

  /// For display only.
  final AgentType agentType;
}

WorkspaceAgentRun? _agentRunOf(
  WorkspaceTabRecord tab,
  AgentStatusEntry? status,
  AgentType? agentType,
) => status != null
    ? WorkspaceAgentRun(tab: tab, status: status)
    : agentType != null
    ? WorkspaceAgentRun.withoutStatus(tab: tab, agentType: agentType)
    : null;

/// Retains the last visible run list for each workspace. The controller
/// publishes new entries for changed sessions and reuses unaffected entries.
/// Compare actual matching tabs and status identities, so unrelated events
/// do not allocate new run objects or lists for every background workspace.
class WorkspaceAgentRunProjectionCache {
  final _byWorkspace = <String, List<WorkspaceAgentRun>>{};

  List<WorkspaceAgentRun> project({
    required String workspaceId,
    required Iterable<WorkspaceTabRecord> tabs,
    required Map<String, AgentStatusEntry> agentStatuses,
    Map<String, TerminalAgentIdentity> agentIdentities = const {},
  }) {
    final previous = _byWorkspace[workspaceId] ?? const <WorkspaceAgentRun>[];
    List<WorkspaceAgentRun>? next;
    var index = 0;
    for (final tab in tabs) {
      final status = matchingAgentStatusForTab(
        tab: tab,
        agentStatuses: agentStatuses,
      );
      final agentType =
          status?.agentType ?? displayAgentTypeForTab(tab, agentIdentities);
      if (agentType == null) {
        continue;
      }
      final old = index < previous.length ? previous[index] : null;
      final unchanged =
          old != null &&
          identical(old.tab, tab) &&
          identical(old.status, status) &&
          old.agentType == agentType;
      if (next == null && !unchanged) {
        next = previous.sublist(0, index);
      }
      if (next != null) {
        next.add(unchanged ? old : _agentRunOf(tab, status, agentType)!);
      }
      index++;
    }
    if (next == null && index == previous.length) {
      return previous;
    }
    final projected = List<WorkspaceAgentRun>.unmodifiable(
      next ?? previous.sublist(0, index),
    );
    if (projected.isEmpty) {
      _byWorkspace.remove(workspaceId);
    } else {
      _byWorkspace[workspaceId] = projected;
    }
    return projected;
  }

  void retainWorkspaces(Map<String, List<WorkspaceTabRecord>> tabsByWorkspace) {
    _byWorkspace.removeWhere(
      (workspaceId, _) => !tabsByWorkspace.containsKey(workspaceId),
    );
  }
}

// Runs keep the incoming tab order (the tab strip order in the sidebar): sorting by status or
// recency would reshuffle sidebar rows on every agent hook event.
List<WorkspaceAgentRun> visibleWorkspaceAgentRuns({
  required Iterable<WorkspaceTabRecord> tabs,
  required Map<String, AgentStatusEntry> agentStatuses,
  Map<String, TerminalAgentIdentity> agentIdentities = const {},
}) {
  final runs = <WorkspaceAgentRun>[];
  for (final tab in tabs) {
    final entry = matchingAgentStatusForTab(
      tab: tab,
      agentStatuses: agentStatuses,
    );
    final run = _agentRunOf(
      tab,
      entry,
      entry == null ? displayAgentTypeForTab(tab, agentIdentities) : null,
    );
    if (run != null) {
      runs.add(run);
    }
  }
  return runs;
}

AgentStatusEntry? aggregateWorkspaceAgentStatus({
  required Iterable<WorkspaceTabRecord> tabs,
  required Map<String, AgentStatusEntry> agentStatuses,
}) {
  return mostUrgentWorkspaceAgentRun(
    visibleWorkspaceAgentRuns(tabs: tabs, agentStatuses: agentStatuses),
  )?.status;
}

/// Picks the run that should drive the workspace glyph, or null when no Agent
/// reports a status.
///
/// Visible runs stay in tab order so expanded sidebar rows do not
/// reshuffle; this ranking is only for the single status shown beside the
/// workspace name.
WorkspaceAgentRun? mostUrgentWorkspaceAgentRun(
  Iterable<WorkspaceAgentRun> runs,
) {
  WorkspaceAgentRun? mostUrgent;
  AgentStatusEntry? mostUrgentStatus;
  for (final run in runs) {
    final status = run.status;
    if (status == null) {
      continue;
    }
    if (mostUrgent == null ||
        _compareAgentRuns(run.tab, status, mostUrgent.tab, mostUrgentStatus!) <
            0) {
      mostUrgent = run;
      mostUrgentStatus = status;
    }
  }
  return mostUrgent;
}

AgentStatusEntry? matchingAgentStatusForTab({
  required WorkspaceTabRecord tab,
  required Map<String, AgentStatusEntry> agentStatuses,
}) {
  final entry = agentStatuses[tab.terminalSessionId];
  return agentStatusMatchesTab(tab, entry) ? entry : null;
}

/// Shared identity guard for map-backed and individual-tab projections.
bool agentStatusMatchesTab(WorkspaceTabRecord tab, AgentStatusEntry? entry) {
  if (tab.kind != WorkspaceTabKind.terminal ||
      entry == null ||
      entry.workspaceId != tab.workspaceId ||
      entry.tabId != tab.id ||
      entry.terminalSessionId != tab.terminalSessionId) {
    return false;
  }
  // The opaque Host activation token follows the native conversation, not
  // the PTY. Ignore an old presence snapshot during a tab/session switch.
  final contextConversation = entry.contextOverview?['conversationId'];
  final tabConversation = tab.payload['agentTitleConversationId'];
  if (contextConversation is String &&
      contextConversation.isNotEmpty &&
      tabConversation is String &&
      tabConversation.isNotEmpty &&
      contextConversation != tabConversation) {
    return false;
  }
  return true;
}

// Urgency ranking for the aggregate workspace status only; row order stays
// in tab order.
int _compareAgentRuns(
  WorkspaceTabRecord aTab,
  AgentStatusEntry a,
  WorkspaceTabRecord bTab,
  AgentStatusEntry b,
) {
  final aPriority = _workspaceStatusPriority(a);
  final bPriority = _workspaceStatusPriority(b);
  if (aPriority != bPriority) {
    return bPriority.compareTo(aPriority);
  }
  final recency = b.updatedAt.compareTo(a.updatedAt);
  if (recency != 0) {
    return recency;
  }
  return aTab.createdAt.compareTo(bTab.createdAt);
}

/// Agents that currently need the user: waiting, blocked, or interrupted.
int pendingReviewAgentCount(Iterable<WorkspaceAgentRun> runs) {
  var count = 0;
  for (final run in runs) {
    if (run.status case final status? when agentStatusNeedsYou(status)) {
      count += 1;
    }
  }
  return count;
}

/// Shared with Agent Activity: interruption and waiting/blocked need the user.
bool agentStatusNeedsYou(AgentStatusEntry status) {
  if (status.interrupted ?? false) {
    return true;
  }
  return switch (status.shownState) {
    AgentStatusState.waiting || AgentStatusState.blocked => true,
    AgentStatusState.working ||
    AgentStatusState.done ||
    AgentStatusState.unknown => false,
  };
}

// Compact tray and Agent Activity treat interruption as attention, not as
// a finished run. Ranking it above working/done keeps the glyph from
// turning green (or spinning) over a leftover interrupted tab.
int _workspaceStatusPriority(AgentStatusEntry status) {
  if (status.interrupted ?? false) {
    return 3;
  }
  return switch (status.shownState) {
    AgentStatusState.blocked => 5,
    AgentStatusState.waiting => 4,
    AgentStatusState.working => 2,
    AgentStatusState.done => 1,
    AgentStatusState.unknown => 0,
  };
}
