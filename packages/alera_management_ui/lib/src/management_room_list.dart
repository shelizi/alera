import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_rooms_controller.dart';

/// The groups above the management chats, busiest first.
class ManagementRoomList extends StatelessWidget {
  const ManagementRoomList({
    super.key,
    required this.controller,
    required this.onOpen,
    this.query = '',
  });
  final ManagementRoomsController controller;
  final ValueChanged<String> onOpen;
  final String query;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) {
      if (!controller.supported || controller.rooms.isEmpty) {
        return const SizedBox.shrink();
      }
      final theme = Theme.of(context);
      int last(ManagementRoom room) => room.lastMessage?.sequence ?? 0;
      final rooms = [
        for (final room in controller.rooms)
          if (room.name.toLowerCase().contains(query)) room,
      ]..sort((a, b) => last(b).compareTo(last(a)));
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Padding(
            padding: EdgeInsets.fromLTRB(12, 8, 12, 2),
            child: ManagementText(
              'Groups',
              style: TextStyle(fontWeight: FontWeight.w600),
            ),
          ),
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 176),
            child: ListView(
              shrinkWrap: true,
              padding: EdgeInsets.zero,
              children: [
                if (query.isEmpty)
                  _row(
                    context,
                    id: '',
                    title: managementText(context, 'All Groups'),
                    icon: Icons.forum_outlined,
                  ),
                for (final room in rooms)
                  _row(
                    context,
                    id: room.projectId,
                    title: room.name,
                    icon: Icons.tag,
                    unread: room.unread,
                  ),
              ],
            ),
          ),
          Divider(height: 9, color: theme.colorScheme.outlineVariant),
        ],
      );
    },
  );

  Widget _row(
    BuildContext context, {
    required String id,
    required String title,
    required IconData icon,
    int unread = 0,
  }) {
    final colors = Theme.of(context).colorScheme;
    return ListTile(
      key: ValueKey('management-room-$id'),
      dense: true,
      visualDensity: VisualDensity.compact,
      minLeadingWidth: 16,
      horizontalTitleGap: 8,
      selected: controller.roomId == id,
      selectedTileColor: colors.secondaryContainer,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
      leading: Icon(icon, size: 16),
      title: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis),
      trailing: unread == 0
          ? null
          : Semantics(
              label: managementText(context, '{count} unread', {
                'count': unread,
              }),
              child: ExcludeSemantics(
                child: Badge(
                  backgroundColor: colors.primary,
                  textColor: colors.onPrimary,
                  label: Text(unread > 99 ? '99+' : '$unread'),
                ),
              ),
            ),
      onTap: () => onOpen(id),
    );
  }
}
