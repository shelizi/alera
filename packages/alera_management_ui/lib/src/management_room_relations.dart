import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_assignment_card.dart';
import 'management_localizations.dart';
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
              child: _entry(context, story[index]),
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

  Widget _entry(BuildContext context, ManagementRoomMessage message) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final local = MaterialLocalizations.of(context);
    final time = message.createdAt?.toLocal();
    final event = message.event;
    return Material(
      color: message.id == widget.messageId
          ? colors.secondaryContainer
          : Colors.transparent,
      borderRadius: BorderRadius.circular(8),
      child: InkWell(
        key: ValueKey('management-related-${message.id}'),
        borderRadius: BorderRadius.circular(8),
        onTap: () => Navigator.of(context).pop(message.id),
        child: Container(
          padding: const EdgeInsets.fromLTRB(8, 4, 8, 6),
          decoration: BoxDecoration(
            border: Border(left: BorderSide(color: colors.outline, width: 2)),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                [
                  message.author == ManagementRoomAuthor.user
                      ? managementText(context, 'You')
                      : message.authorName,
                  if (message.target case final target?)
                    managementText(context, 'To: {name}', {
                      'name': target.name,
                    }),
                  if (event != null)
                    managementText(context, managementAssignmentLook(event).$1),
                  if (time != null)
                    '${local.formatShortMonthDay(time)} ${local.formatTimeOfDay(TimeOfDay.fromDateTime(time), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context))}',
                ].join(' · '),
                style: muted,
              ),
              Text(
                message.text.trim(),
                maxLines: 6,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodyMedium,
              ),
            ],
          ),
        ),
      ),
    );
  }
}
