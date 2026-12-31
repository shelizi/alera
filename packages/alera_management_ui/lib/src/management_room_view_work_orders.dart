part of 'management_room_view.dart';

extension _RoomViewWorkOrders on _ManagementRoomViewState {
  /// Work on another computer is asked about first, and again when the Host
  /// says that it was taken over.
  Future<void> _stopWork(ManagementAssignment item) async {
    final remote = item.remote;
    if (remote != null &&
        !await confirmManagementPeerOrder(
          context,
          title: 'Stop Work on {name}?',
          lines: const ['The Agent working on it there is stopped.'],
          action: 'Stop',
          values: {'name': remote.hostName},
          touch: widget.touch,
        )) {
      return;
    }
    await _rooms.stop(item);
  }

  Future<void> _takeBack(ManagementAssignment item) async {
    final name = item.remote!.hostName;
    if (await confirmManagementPeerOrder(
      context,
      title: 'Take Back From {name}?',
      lines: const [
        '{name} is no longer in charge. Whoever gave the work out is in charge again.',
      ],
      action: 'Take Back',
      values: {'name': name},
      touch: widget.touch,
    )) {
      await _rooms.takeBackRemote(item);
    }
  }

  Future<void> _takeOver(ManagementAssignment item) async {
    if (await confirmManagementPeerOrder(
      context,
      title: 'Take Over This Work?',
      lines: const [
        'You take charge here. The lead on {name} can no longer give it orders until you hand it back.',
      ],
      action: 'Take Over',
      values: {'name': item.from ?? ''},
      touch: widget.touch,
    )) {
      await _rooms.takeOverPeer(item);
    }
  }

  Future<void> _askLeadToJoin(ManagementAssignment item) async {
    if (await confirmManagementPeerOrder(
      context,
      title: 'Ask the Lead to Join?',
      lines: const [
        'The lead on this computer checks this work until you accept it or hand it back. The lead on {name} only sees how it goes.',
      ],
      action: 'Ask to Join',
      values: {'name': item.from ?? ''},
      touch: widget.touch,
    )) {
      await _rooms.askLeadForPeer(item);
    }
  }

  /// Asks the other computer now. Only this computer reaches it.
  VoidCallback? _checkOf(ManagementAssignment? item) =>
      item?.remote?.canCheck == true &&
          widget.canControl &&
          !_rooms.client.isRemote
      ? () => unawaited(_rooms.checkRemote(item!))
      : null;

  Future<void> _closeWorker(ManagementAssignment item) async {
    final answer = await _rooms.close(item);
    if (answer == null || answer.closed || !mounted) return;
    if (await confirmManagementRoomClosing(context, item.profileName, answer)) {
      await _rooms.close(item, confirmed: true);
    }
  }
}
