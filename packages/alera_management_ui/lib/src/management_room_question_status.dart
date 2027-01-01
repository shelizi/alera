import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_transcript_line.dart';

/// The time of day, after the date for an earlier day.
String managementMessageTime(BuildContext context, DateTime at) {
  final time = at.toLocal();
  final local = MaterialLocalizations.of(context);
  return [
    if (!DateUtils.isSameDay(time, DateTime.now()))
      local.formatShortMonthDay(time),
    local.formatTimeOfDay(
      TimeOfDay.fromDateTime(time),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    ),
  ].join(' ');
}

/// The first line of a question that takes no answer any more: that the user
/// answered it, or why nobody has to. Each has a sign of its own, so they
/// differ without their colors.
class ManagementQuestionStatus extends StatelessWidget {
  const ManagementQuestionStatus(this.asked, {super.key, this.answeredAt});
  final ManagementRoomQuestions asked;

  /// When the card sent the answer, if that message is at hand.
  final DateTime? answeredAt;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final answered = asked.answered;
    final by = asked.ended?.by ?? '';
    final reason = asked.ended?.reason ?? '';
    final (icon, words) = switch (asked.state) {
      ManagementRoomQuestionState.answered => (
        Icons.check_circle,
        'You answered',
      ),
      ManagementRoomQuestionState.withdrawn => (
        Icons.undo,
        by.isEmpty ? 'Withdrawn: {reason}' : 'Withdrawn by {name}: {reason}',
      ),
      ManagementRoomQuestionState.notNeeded => (
        Icons.block,
        'Marked as not needed',
      ),
      ManagementRoomQuestionState.replaced => (
        Icons.refresh,
        'Asked again in a newer message',
      ),
      ManagementRoomQuestionState.terminal => (
        Icons.terminal,
        reason.isEmpty
            ? 'Handled in the Terminal'
            : 'Handled in the Terminal: {reason}',
      ),
      ManagementRoomQuestionState.closed ||
      ManagementRoomQuestionState.waiting => (
        Icons.lock_outline,
        'This question is closed.',
      ),
    };
    final color = answered
        ? ManagementColors.done
        : theme.colorScheme.onSurfaceVariant;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 6,
      children: [
        Icon(icon, size: 16, color: color),
        Expanded(
          child: Text(
            [
              managementText(context, words, {'name': by, 'reason': reason}),
              if (answeredAt case final at? when answered)
                managementMessageTime(context, at),
            ].join(' · '),
            style: theme.textTheme.bodySmall?.copyWith(
              color: color,
              fontWeight: answered ? FontWeight.w600 : null,
            ),
          ),
        ),
      ],
    );
  }
}

/// The message with which the user answered a question, looking like an own
/// answer in its card. Leads to that message.
class ManagementQuestionReply extends StatelessWidget {
  const ManagementQuestionReply(
    this.text, {
    super.key,
    this.onShow,
    this.touch = false,
  });

  /// Blank when only files were sent.
  final String text;
  final VoidCallback? onShow;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    final show = managementText(context, 'Go to Your Answer');
    final words = text.trim();
    return Tooltip(
      message: onShow == null ? '' : show,
      child: InkWell(
        key: const Key('management-room-answered-by'),
        onTap: onShow,
        borderRadius: BorderRadius.circular(6),
        child: DefaultSelectionStyle.merge(
          mouseCursor: onShow == null ? null : SystemMouseCursors.click,
          child: Container(
            constraints: BoxConstraints(minHeight: touch ? 44 : 0),
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
            decoration: BoxDecoration(
              color: ManagementColors.mine.withValues(alpha: 0.12),
              borderRadius: BorderRadius.circular(6),
            ),
            child: Row(
              spacing: 8,
              children: [
                const Icon(
                  Icons.check_circle,
                  size: 18,
                  color: ManagementColors.mine,
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      if (words.isNotEmpty)
                        Text(
                          words,
                          maxLines: 3,
                          overflow: TextOverflow.ellipsis,
                          style: managementBody(context)
                              .copyWith(fontWeight: FontWeight.w600),
                        ),
                      ManagementText(
                        'Your Own Answer',
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: muted,
                        ),
                      ),
                    ],
                  ),
                ),
                if (onShow != null)
                  Icon(Icons.arrow_forward, size: 16, color: muted),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
