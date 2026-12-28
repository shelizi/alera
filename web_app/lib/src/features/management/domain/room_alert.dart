import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/domain/agent_alert.dart';

/// Names no task, because the system may show it on a locked screen.
AgentAlert roomAlertOf(ManagementAssignment worker, Translate tr) {
  final name = agentDisplayName(worker.agentType);
  return AgentAlert(
    tag: 'room.${worker.id}',
    title: worker.state == .failed
        ? tr('{agent} did not start', {'agent': name})
        : tr('{agent} stopped without a report', {'agent': name}),
    body: worker.workspaceName.isEmpty
        ? tr('Open the group chat')
        : tr('Workspace {workspace}', {'workspace': worker.workspaceName}),
  );
}

/// Finds the workers that failed or were lost since the last look.
class RoomAlertTracker {
  Map<String, ManagementAssignmentState>? _seen;

  /// By the clock of the Host, so that old work that comes into the list later
  /// is not taken for news.
  DateTime? _until;

  /// The first look only learns what is already there.
  List<ManagementAssignment> look(List<ManagementAssignment> workers) {
    final seen = _seen;
    final until = _until;
    _seen = {...?seen, for (final worker in workers) worker.id: worker.state};
    for (final worker in workers) {
      final at = worker.updatedAt;
      if (at != null && (_until?.isBefore(at) ?? true)) _until = at;
    }
    if (seen == null) return const [];
    return [
      for (final worker in workers)
        if ((worker.state == .failed || worker.state == .lost) &&
            seen[worker.id] != worker.state &&
            (seen.containsKey(worker.id) ||
                until == null ||
                (worker.updatedAt?.isAfter(until) ?? false)))
          worker,
    ];
  }
}
