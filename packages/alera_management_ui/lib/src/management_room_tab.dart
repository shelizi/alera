import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_room_view.dart';
import 'management_rooms_controller.dart';

/// One group chat on a page of its own.
class ManagementRoomTab extends StatefulWidget {
  const ManagementRoomTab({
    super.key,
    required this.client,
    required this.changes,
    required this.projectId,
    required this.memory,
    this.onNamed,
    this.onGone,
    this.onOpenChat,
    this.openWorker,
  });
  final ManagementAgentClient client;

  /// Read once, when the page is built.
  final Stream<String?> changes;
  final String projectId;
  final ManagementSessionMemory memory;
  final ValueChanged<String>? onNamed;

  /// The project was removed.
  final VoidCallback? onGone;
  final ValueChanged<String>? onOpenChat;
  final Future<bool> Function(ManagementAssignment worker)? openWorker;

  @override
  State<ManagementRoomTab> createState() => _ManagementRoomTabState();
}

class _ManagementRoomTabState extends State<ManagementRoomTab> {
  late final _rooms = ManagementRoomsController(widget.client, widget.changes)
    ..open(widget.projectId)
    ..addListener(_changed);
  String? _name;

  void _changed() {
    if (_rooms.rooms.isEmpty) return;
    final room = _rooms.room;
    if (room != null && room.name == _name) return;
    _name = room?.name;
    // The page may be building, and its owner is above it.
    scheduleMicrotask(() {
      if (!mounted) return;
      room == null ? widget.onGone?.call() : widget.onNamed?.call(room.name);
    });
  }

  @override
  void dispose() {
    _rooms.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ManagementRoomView(
    controller: _rooms,
    drafts: widget.memory.roomDrafts,
    onOpenChat: widget.onOpenChat,
    openWorker: widget.openWorker,
  );
}
