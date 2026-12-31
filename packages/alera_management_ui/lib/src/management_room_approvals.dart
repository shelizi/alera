import 'package:alera_management/alera_management.dart';

import 'management_room_act.dart';

/// A request of the [lead] or of a [worker], one of [count].
typedef ManagementRoomAsked = ({
  String key,
  ManagementRoomLead? lead,
  ManagementAssignment? worker,
  int count,
});

/// The requests of Agents that wait for an approval, and the decisions on them.
class ManagementRoomApprovals {
  ManagementRoomApprovals({
    required this.client,
    required this.act,
    required this.notify,
    required this.refresh,
  });

  final ManagementAgentClient Function() client;
  final ManagementRoomAct act;
  final void Function() notify;
  final void Function() refresh;

  /// Answers on their way, and those the Host took but has not caught up with.
  final _decided = <String>{};
  String? _asking;

  /// The one request to show, and how many there are. The one that was shown
  /// before stays, so that none takes the place of another below the pointer.
  ManagementRoomAsked? asked(
    ManagementRoomLead? lead,
    Iterable<ManagementAssignment> workers,
  ) {
    final all = <ManagementRoomAsked>[
      if (lead case final bot?)
        if (bot.approval case final asked?)
          if (!_decided.contains(asked.key))
            (key: asked.key, lead: bot, worker: null, count: 0),
      for (final worker in workers)
        if (worker.approval case final asked?)
          if (!_decided.contains(asked.id))
            (key: asked.id, lead: null, worker: worker, count: 0),
    ];
    final shown =
        all.where((one) => one.key == _asking).firstOrNull ?? all.firstOrNull;
    _asking = shown?.key;
    return shown == null
        ? null
        : (
            key: shown.key,
            lead: shown.lead,
            worker: shown.worker,
            count: all.length,
          );
  }

  Future<bool> _answer(String key, Future<Object?> Function() send) async {
    if (!_decided.add(key)) return false;
    notify();
    final saved = await act(
      () async => await send(),
      'The answer was not given. The Agent may ask for something else now.',
    );
    if (!saved) _decided.remove(key);
    refresh();
    notify();
    return saved;
  }

  /// Gives the lead one of the [ManagementLeadApproval.permission] options.
  /// Null cancels its request.
  Future<bool> decideLead(ManagementLeadApproval asked, String? option) =>
      _answer(
        asked.key,
        () => client().permission(asked.scope, asked.turnId, asked.id, option),
      );

  Future<bool> decide(ManagementAssignment item, {required bool allow}) async {
    final asked = item.approval;
    if (asked == null) return false;
    return _answer(
      asked.id,
      () => client().answerWorkerApproval(
        assignmentId: item.id,
        approvalId: asked.id,
        allow: allow,
      ),
    );
  }
}
