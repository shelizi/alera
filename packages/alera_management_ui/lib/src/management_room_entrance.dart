import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_rooms_controller.dart';

/// Leads to the group chat, above the management chats.
class ManagementRoomEntrance extends StatelessWidget {
  const ManagementRoomEntrance({
    super.key,
    required this.controller,
    required this.onOpen,
    this.query = '',
  });
  final ManagementRoomsController controller;
  final VoidCallback onOpen;
  final String query;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) {
      final title = managementText(context, 'Group Chat');
      if (!controller.supported ||
          controller.rooms.isEmpty ||
          !title.toLowerCase().contains(query)) {
        return const SizedBox.shrink();
      }
      final colors = Theme.of(context).colorScheme;
      final unread = controller.unread;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ListTile(
            key: const Key('management-room-entrance'),
            dense: true,
            visualDensity: VisualDensity.compact,
            minLeadingWidth: 16,
            horizontalTitleGap: 8,
            selected: controller.project != null,
            selectedTileColor: colors.secondaryContainer,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(8),
            ),
            leading: const Icon(Icons.forum_outlined, size: 16),
            title: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis),
            trailing: unread == 0
                ? null
                : Semantics(
                    label: managementText(context, '{count} unread', {
                      'count': unread,
                    }),
                    child: ExcludeSemantics(
                      child: Badge(
                        backgroundColor: ManagementColors.waiting,
                        textColor: ManagementColors.onWaiting,
                        label: Text(unread > 99 ? '99+' : '$unread'),
                      ),
                    ),
                  ),
            onTap: onOpen,
          ),
          Divider(height: 9, color: colors.outlineVariant),
        ],
      );
    },
  );
}
