import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard_actions.dart';

enum DashboardBatchMode { completed, active }

enum DashboardCompletionAction { read, unread, hide, show }

const dashboardBatchLimit = 50;

bool eligibleDashboardBatchEntry(
  MobileAgentDashboardEntry entry,
  DashboardBatchMode mode,
) => switch (mode) {
  DashboardBatchMode.completed => entry.completionRevision != null,
  DashboardBatchMode.active =>
    entry.presence.canInterrupt && entry.presence.agentType.trim().isNotEmpty,
};

/// Freeze the selected activation/epoch rather than resolving a new run using
/// the same workspace/tab/session IDs. Keep full Host timestamp precision.
bool matchesDashboardBatchObservation(
  MobileAgentDashboardEntry observed,
  MobileAgentDashboardEntry current,
  DashboardBatchMode mode,
) {
  if (observed.identity != current.identity ||
      observed.presence.agentType != current.presence.agentType ||
      !eligibleDashboardBatchEntry(current, mode) ||
      !eligibleDashboardBatchEntry(observed, mode)) {
    return false;
  }
  return switch (mode) {
    DashboardBatchMode.completed =>
      observed.completionRevision == current.completionRevision,
    DashboardBatchMode.active =>
      observed.presence.state == current.presence.state &&
          observed.presence.stateStartedAtRevision ==
              current.presence.stateStartedAtRevision,
  };
}

/// A snapshot must uniquely identify every requested agent. This is also used
/// immediately before a local acknowledgement; stale rows are never silently
/// substituted with the latest completion.
MobileAgentDashboardEntry? currentDashboardBatchEntry(
  MobileAgentDashboardEntry observed,
  Iterable<MobileAgentDashboardEntry> current,
  DashboardBatchMode mode,
) {
  final matches = current
      .where((entry) => entry.identity == observed.identity)
      .toList();
  if (matches.length != 1 ||
      !matchesDashboardBatchObservation(observed, matches.single, mode)) {
    return null;
  }
  return matches.single;
}

int applyDashboardCompletionBatch({
  required MobileAgentDashboardViewState view,
  required Iterable<MobileAgentDashboardEntry> observed,
  required Iterable<MobileAgentDashboardEntry> current,
  required DashboardCompletionAction action,
}) {
  var applied = 0;
  for (final entry in observed) {
    final match = currentDashboardBatchEntry(
      entry,
      current,
      DashboardBatchMode.completed,
    );
    if (match == null) continue;
    final changed = switch (action) {
      DashboardCompletionAction.read => view.setRead(entry, match, true),
      DashboardCompletionAction.unread => view.setRead(entry, match, false),
      DashboardCompletionAction.hide => view.setCompletionHidden(
        entry,
        match,
        true,
      ),
      DashboardCompletionAction.show => view.setCompletionHidden(
        entry,
        match,
        false,
      ),
    };
    if (changed) applied++;
  }
  return applied;
}

class DashboardInterruptBatchReceipt {
  const DashboardInterruptBatchReceipt({
    required this.requested,
    required this.confirmed,
    required this.uncertain,
  });
  final int requested;
  final int confirmed;
  final bool uncertain;
  bool get complete => requested == confirmed;
}

/// Recheck exact identities and epochs from the paired Host before every
/// interrupt. The existing verified Host RPC rechecks the observed run
/// atomically; no PTY attach, generic input, or terminate call is used.
Future<DashboardInterruptBatchReceipt> interruptDashboardBatch({
  required List<MobileAgentDashboardEntry> observed,
  required MobileWorkspaceClient workspaceClient,
  required MobileTerminalClient terminalClient,
  required bool Function() stillCurrent,
  void Function(int confirmed)? onProgress,
}) async {
  final requested = observed.length;
  var confirmed = 0;
  var uncertain = false;
  DashboardInterruptBatchReceipt receipt() => DashboardInterruptBatchReceipt(
    requested: requested,
    confirmed: confirmed,
    uncertain: uncertain,
  );
  if (requested == 0 ||
      requested > dashboardBatchLimit ||
      observed.map((entry) => entry.identity).toSet().length != requested ||
      !workspaceClient.supportsWorkspaceSidebarParity ||
      terminalClient is! MobileVerifiedAgentInterruptClient ||
      !(terminalClient as MobileVerifiedAgentInterruptClient)
          .supportsVerifiedAgentInterrupt) {
    return receipt();
  }
  try {
    for (var i = 0; i < observed.length; i++) {
      if (!stillCurrent()) break;
      final snapshot = await workspaceClient.workspaceSidebarSnapshot();
      if (!stillCurrent()) break;
      final current = buildMobileAgentDashboard(
        workspaces: snapshot.workspaces,
        projects: snapshot.projects,
        presence: snapshot.agentPresence,
        pinnedTerminalTabs: snapshot.pinnedTerminalTabs,
      ).expand((group) => group.entries).toList();
      // Stop the entire remaining batch if any reviewed run changed.
      final remaining = observed.skip(i);
      if (remaining.any(
        (entry) =>
            snapshot.agentPresence
                    .where(
                      (status) =>
                          status.terminalSessionId ==
                          entry.presence.terminalSessionId,
                    )
                    .length !=
                1 ||
            currentDashboardBatchEntry(
                  entry,
                  current,
                  DashboardBatchMode.active,
                ) ==
                null,
      )) {
        break;
      }
      final target = observed[i];
      final tab = requireDashboardAgentTab(
        await terminalClient.listTabs(target.workspace.id),
        target.presence,
      );
      if (!stillCurrent() ||
          tab.hasTransferEvidence ||
          tab.payload['automationOwned'] == true ||
          (tab.contextOwner != null &&
              tab.contextOwner!.conversationId !=
                  target.identity.conversationId)) {
        break;
      }
      // No second identity lookup after the guard. The verified endpoint uses
      // the original workspace/tab/session/type/state/exact state revision.
      uncertain = true;
      await (terminalClient as MobileVerifiedAgentInterruptClient)
          .interruptObservedAgent(target.presence);
      uncertain = false;
      confirmed++;
      onProgress?.call(confirmed);
    }
  } on Object {
    // Lost acknowledgement must not trigger automatic retry or proceed to the
    // next Agent. The user receives the confirmed prefix and can refresh.
  }
  return receipt();
}
