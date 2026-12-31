import 'package:alera_management/alera_management.dart';

import 'management_host_reason.dart';
import 'management_room_act.dart';

/// What the user orders from work on another computer.
enum ManagementPeerOrder { send, retry, accept, stop }

/// Asks the user whether an order goes out although someone on [computer] is in
/// charge of the work.
typedef ManagementTakenOverQuestion = Future<bool> Function(
  ManagementPeerOrder order,
  String computer,
);

/// Sends an order, once more with the confirmation when the work was taken over
/// and the user agreed. False when the user did not.
typedef ManagementConfirmedOrder = Future<bool> Function(
  String work,
  ManagementPeerOrder order,
  Future<void> Function(bool confirmed) send,
);

/// What the user does with the work of Agents.
class ManagementRoomWorkActions {
  ManagementRoomWorkActions({
    required this.client,
    required this.act,
    required this.confirmed,
    required this.notify,
    required this.refresh,
    required this.reload,
  });

  final ManagementAgentClient Function() client;
  final ManagementRoomAct act;
  final ManagementConfirmedOrder confirmed;
  final void Function() notify;
  final void Function() refresh;

  /// Reads the messages again. Null when none are shown.
  final Future<void>? Function() reload;

  final _takingBack = <String>{};

  bool isTakingBack(String worker) => _takingBack.contains(worker);

  Future<bool> takeBackRemote(ManagementAssignment item) async {
    if (!_takingBack.add(item.id)) return false;
    notify();
    try {
      return await peerOrder(
        () => client().takeBackRemoteWork(item.id),
        'The work could not be taken back. Try again.',
      );
    } finally {
      _takingBack.remove(item.id);
      notify();
    }
  }

  Future<bool> peerOrder(Future<void> Function() send, String failure) async {
    final done = await act(send, failure, reasons: true);
    if (reload() case final reading?) await reading;
    return done;
  }

  final _accepting = <String>{};
  final _notAccepted = <String, String>{};

  bool isAccepting(String worker) => _accepting.contains(worker);

  /// Why it could not be marked as done, when this app tried.
  String? refusal(String worker) => _notAccepted[worker];

  /// What the button of a report does. With a lead nothing is accepted by it:
  /// the lead is asked to check the result.
  Future<bool> finish(ManagementAssignment item) async {
    if (!_accepting.add(item.id)) return false;
    _notAccepted.remove(item.id);
    notify();
    try {
      if (item.leadCheck != null) {
        await client().askLeadToCheck(item.id);
      } else {
        return await confirmed(
          item.id,
          ManagementPeerOrder.accept,
          (confirmed) => client().acceptRoomWork(
            item.id,
            managementMarkedDone,
            confirmed: confirmed,
          ),
        );
      }
      return true;
    } catch (error) {
      _notAccepted[item.id] =
          managementHostReason(error) ??
          (item.remote != null
              ? 'The work could not be accepted on the other computer. Try again.'
              : item.leadCheck == null
              ? 'The work could not be marked as done. Its state may have changed.'
              : 'The lead could not be asked. Try again.');
      return false;
    } finally {
      // What the card showed may have been old, also when it worked.
      if (reload() case final reading?) await reading;
      _accepting.remove(item.id);
      notify();
    }
  }

  Future<bool> stop(ManagementAssignment item) => act(
    () => confirmed(
      item.id,
      ManagementPeerOrder.stop,
      (confirmed) => client().stopRoomWork(item.id, confirmed: confirmed),
    ),
    item.remote != null
        ? 'The other computer could not be asked to stop it. Try again.'
        : item.workerBotId == null
        ? 'The worker could not be stopped. Open its Terminal to check it.'
        : 'The answer could not be stopped. Try again.',
    reasons: item.remote != null,
  );

  final _changing = <String>{};

  /// Whether an Agent is being closed or opened right now.
  bool isChanging(String worker) => _changing.contains(worker);

  Future<bool> _change(
    ManagementAssignment item,
    Future<void> Function() action,
    String failure,
  ) async {
    if (!_changing.add(item.id)) return false;
    final done = await act(action, failure);
    _changing.remove(item.id);
    refresh();
    notify();
    return done;
  }

  /// The last closed Agent, when it left something uncommitted behind.
  ({String name, ManagementRoomClosing closing})? get leftBehind => _leftBehind;
  ({String name, ManagementRoomClosing closing})? _leftBehind;

  void forgetLeftBehind() {
    if (_leftBehind == null) return;
    _leftBehind = null;
    notify();
  }

  /// Null when it failed. Not closed means that the user has to confirm.
  Future<ManagementRoomClosing?> close(
    ManagementAssignment item, {
    bool confirmed = false,
  }) async {
    ManagementRoomClosing? answer;
    _leftBehind = null;
    await _change(item, () async {
      final closing = answer = await client().closeRoomWorker(
        item.id,
        confirmed: confirmed,
      );
      if (closing.closed && (closing.changes > 0 || closing.unsure)) {
        _leftBehind = (name: item.profileName, closing: closing);
      }
    }, 'The Agent could not be closed. Open its Terminal to check it.');
    return answer;
  }

  Future<bool> reopen(ManagementAssignment item) => _change(
    item,
    () => client().reopenRoomWorker(item.id),
    'The Agent could not be opened again. Its worktree may be in use.',
  );
}
