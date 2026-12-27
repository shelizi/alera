import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_room_message_line.dart';
import 'management_rooms_controller.dart';

/// Shows what led to a message and what came of it. Returns the message that
/// was chosen there.
Future<String?> showManagementRoomRelations(
  BuildContext context, {
  required ManagementRoomsController rooms,
  required String messageId,
}) {
  final locale = managementLocale(context);
  final theme = Theme.of(context);
  return showDialog<String>(
    context: context,
    builder: (_) => ManagementLocaleScope(
      locale: locale,
      child: Theme(
        data: theme,
        child: _Relations(rooms: rooms, messageId: messageId),
      ),
    ),
  );
}

class _Relations extends StatefulWidget {
  const _Relations({required this.rooms, required this.messageId});
  final ManagementRoomsController rooms;
  final String messageId;

  @override
  State<_Relations> createState() => _RelationsState();
}

class _RelationsState extends State<_Relations> {
  late final Future<List<ManagementRoomMessage>> _story = widget.rooms
      .relations(widget.messageId);

  /// How many answers lead from the beginning to each message.
  Map<String, int> _depths(List<ManagementRoomMessage> story) {
    final depths = <String, int>{};
    for (final message in story) {
      final before = depths[message.replyTo];
      depths[message.id] = before == null ? 0 : before + 1;
    }
    return depths;
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const ManagementText('Related Messages'),
    content: SizedBox(
      width: 560,
      child: FutureBuilder(
        future: _story,
        builder: (context, loaded) {
          final story = loaded.data;
          if (loaded.hasError) {
            return const ManagementText(
              'The related messages could not be loaded. Try again.',
            );
          }
          if (story == null) return const ManagementText('Loading…');
          final depths = _depths(story);
          return ListView.separated(
            shrinkWrap: true,
            itemCount: story.length,
            separatorBuilder: (_, _) => const SizedBox(height: 4),
            itemBuilder: (context, index) => Padding(
              // Deep stories stay readable on a phone.
              padding: EdgeInsets.only(
                left: 16.0 * depths[story[index].id]!.clamp(0, 4),
              ),
              child: ManagementRoomMessageLine(
                key: ValueKey('management-related-${story[index].id}'),
                message: story[index],
                marked: story[index].id == widget.messageId,
                onTap: () => Navigator.of(context).pop(story[index].id),
              ),
            ),
          );
        },
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const ManagementText('Close'),
      ),
    ],
  );
}
