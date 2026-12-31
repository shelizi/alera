import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';

/// The first line of a question that takes no answer any more: that the user
/// answered it, or why nobody has to. Each has a sign of its own, so they
/// differ without their colors.
class ManagementQuestionStatus extends StatelessWidget {
  const ManagementQuestionStatus(this.asked, {super.key});
  final ManagementRoomQuestions asked;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final answered = asked.answers != null;
    final by = asked.ended?.by ?? '';
    final reason = asked.ended?.reason ?? '';
    final (icon, words) = switch (asked.ended?.how) {
      _ when answered => (Icons.check_circle, 'You answered'),
      ManagementRoomQuestionEnd.withdrawn => (
        Icons.undo,
        by.isEmpty ? 'Withdrawn: {reason}' : 'Withdrawn by {name}: {reason}',
      ),
      ManagementRoomQuestionEnd.notNeeded => (
        Icons.block,
        'Marked as not needed',
      ),
      ManagementRoomQuestionEnd.replaced => (
        Icons.refresh,
        'Asked again in a newer message',
      ),
      null => (Icons.lock_outline, 'This question is closed.'),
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
          child: ManagementText(
            words,
            values: {'name': by, 'reason': reason},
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
