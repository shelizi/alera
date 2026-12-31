import 'package:alera_management/alera_management.dart';

import 'management_room_act.dart';

/// Keeps messages at the top, and takes them down again.
class ManagementRoomPinning {
  ManagementRoomPinning({
    required this.client,
    required this.act,
    required this.reload,
  });

  final ManagementAgentClient Function() client;
  final ManagementRoomAct act;

  /// Reads the pins again.
  final Future<void> Function() reload;

  Future<bool> pin(String message, {required bool pinned}) => act(
    () async {
      await client().pinRoomMessage(message, pinned: pinned);
      await reload();
    },
    pinned
        ? 'The message could not be pinned. Try again.'
        : 'The message could not be unpinned. Try again.',
  );
}
