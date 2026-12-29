/// Which group chats someone looks at right now. Their messages need no
/// notification.
class RoomsInView {
  final _views = <Object, ({String hostId, bool Function() seen})>{};

  /// Told when the group chat of a Host comes into view.
  void Function(String hostId)? onSeen;

  void show(Object view, String hostId, bool Function() seen) {
    _views[view] = (hostId: hostId, seen: seen);
    if (seen()) onSeen?.call(hostId);
  }

  void remove(Object view) => _views.remove(view);

  bool sees(String hostId) =>
      _views.values.any((view) => view.hostId == hostId && view.seen());
}
