import 'dart:async';

/// Carries out what the user asked of the Host. A failure shows as [failure],
/// or with [reasons] in the words of the Host, and everyone who listens hears
/// that it is over.
typedef ManagementRoomAct = Future<bool> Function(
  FutureOr<void> Function() action,
  String failure, {
  bool reasons,
});
