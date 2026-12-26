import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_room_view.dart';
import 'management_rooms_controller.dart';

/// The group chat on a page of its own.
class ManagementRoomTab extends StatefulWidget {
  const ManagementRoomTab({
    super.key,
    required this.client,
    required this.changes,
    required this.memory,
    this.onOpenChat,
    this.openWorker,
    this.agentIcon,
  });
  final ManagementAgentClient client;

  /// Read once, when the page is built.
  final Stream<String?> changes;
  final ManagementSessionMemory memory;
  final ValueChanged<String>? onOpenChat;
  final Future<bool> Function(ManagementAssignment worker)? openWorker;
  final Widget Function(String provider, double size)? agentIcon;

  @override
  State<ManagementRoomTab> createState() => _ManagementRoomTabState();
}

class _ManagementRoomTabState extends State<ManagementRoomTab> {
  late final _rooms = ManagementRoomsController(widget.client, widget.changes)
    ..open('');

  @override
  void dispose() {
    _rooms.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ManagementRoomView(
    controller: _rooms,
    memory: widget.memory,
    onOpenChat: widget.onOpenChat,
    openWorker: widget.openWorker,
    agentIcon: widget.agentIcon,
  );
}
