import 'package:alera_management/alera_management.dart';
import 'package:alera_shared/chat_card_words.dart';
import 'package:flutter/material.dart';

import 'management_assignment_card.dart';
import 'management_close_question.dart';
import 'management_localizations.dart';

/// A message outside the chat: who wrote it, when, and how it begins.
class ManagementRoomMessageLine extends StatelessWidget {
  const ManagementRoomMessageLine({
    super.key,
    required this.message,
    required this.onTap,
    this.marked = false,
    this.maxLines = 6,
    this.projectName,
    this.trailing,
    this.body,
  });
  final ManagementRoomMessage message;
  final VoidCallback onTap;
  final bool marked;
  final int maxLines;
  final String? projectName;
  final Widget? trailing;

  /// Shows the text in full instead.
  final Widget? body;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final local = MaterialLocalizations.of(context);
    final time = message.createdAt?.toLocal();
    final event = message.event;
    return Material(
      color: marked ? colors.secondaryContainer : Colors.transparent,
      borderRadius: BorderRadius.circular(8),
      child: InkWell(
        borderRadius: BorderRadius.circular(8),
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.fromLTRB(8, 4, 8, 6),
          decoration: BoxDecoration(
            border: Border(left: BorderSide(color: colors.outline, width: 2)),
          ),
          child: Row(
            children: [
              Expanded(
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
                          managementText(
                            context,
                            managementAssignmentLook(event).$1,
                          ),
                        if (projectName case final name?) '# $name',
                        if (time != null)
                          '${local.formatShortMonthDay(time)} ${local.formatTimeOfDay(TimeOfDay.fromDateTime(time), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context))}',
                      ].join(' · '),
                      style: muted,
                    ),
                    body ??
                        Text(
                          managementHostWords(
                            context,
                            chatCardWords(message.text).trim(),
                          ),
                          maxLines: maxLines,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodyMedium,
                        ),
                  ],
                ),
              ),
              ?trailing,
            ],
          ),
        ),
      ),
    );
  }
}
