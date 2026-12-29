import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_close_question.dart';
import 'management_colors.dart';
import 'management_localizations.dart';

/// A question that waits for the user, in the list above the composer.
typedef ManagementRoomWaitingQuestion = ({
  ManagementRoomMessage message,
  String place,

  /// Shows its card in the chat.
  VoidCallback open,

  /// The same card for the list. Null for whoever cannot answer.
  WidgetBuilder? card,
});

/// A Bot that waits for an approval. [open] leads to its own chat, which shows
/// it in full.
typedef ManagementRoomWaitingApproval = ({
  ManagementRoomWaitingBot bot,
  VoidCallback? open,
});

/// The first line of what is asked, in the language of the app.
String managementQuestionTitle(BuildContext context, ManagementRoomMessage it) {
  final first = it.question?.items.firstOrNull?.question ?? it.text;
  return managementCloseQuestion(context, first.trim().split('\n').first);
}

class ManagementRoomWaitingQuestionRow extends StatelessWidget {
  const ManagementRoomWaitingQuestionRow({
    super.key,
    required this.question,
    required this.answering,
    required this.onAnswer,
    required this.onOpen,
    this.touch = false,
  });
  final ManagementRoomWaitingQuestion question;

  /// Whether the card shows below.
  final bool answering;
  final VoidCallback onAnswer;
  final VoidCallback onOpen;
  final bool touch;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    mainAxisSize: MainAxisSize.min,
    children: [
      _Line(
        icon: Icons.help_outline,
        title: [
          question.message.authorName,
          managementQuestionTitle(context, question.message),
        ].where((part) => part.isNotEmpty).join(' · '),
        below: question.place,
        hint: 'Show in Chat',
        touch: touch,
        onTap: onOpen,
        trailing: question.card == null
            ? null
            : TextButton(
                key: ValueKey(
                  'management-waiting-answer-${question.message.id}',
                ),
                style: TextButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                  padding: const EdgeInsets.symmetric(horizontal: 8),
                  minimumSize: Size(0, touch ? 40 : 26),
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  foregroundColor: ManagementColors.link,
                  textStyle: Theme.of(context).textTheme.labelMedium,
                ),
                onPressed: onAnswer,
                child: ManagementText(answering ? 'Collapse' : 'Answer'),
              ),
      ),
      if (answering)
        if (question.card case final card?)
          Padding(
            padding: const EdgeInsets.fromLTRB(0, 0, 6, 8),
            child: card(context),
          ),
    ],
  );
}

class ManagementRoomWaitingApprovalRow extends StatelessWidget {
  const ManagementRoomWaitingApprovalRow({
    super.key,
    required this.approval,
    this.touch = false,
  });
  final ManagementRoomWaitingApproval approval;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final bot = approval.bot;
    return _Line(
      icon: Icons.verified_user_outlined,
      title: [
        bot.name,
        managementText(
          context,
          bot.proposal ? 'Proposes a Change' : 'Asks for Approval',
        ),
      ].where((part) => part.isNotEmpty).join(' · '),
      below: bot.title,
      hint: 'Open Chat',
      touch: touch,
      onTap: approval.open,
    );
  }
}

class _Line extends StatelessWidget {
  const _Line({
    required this.icon,
    required this.title,
    required this.below,
    required this.hint,
    required this.touch,
    required this.onTap,
    this.trailing,
  });
  final IconData icon;
  final String title;
  final String below;
  final String hint;
  final bool touch;
  final VoidCallback? onTap;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    final line = InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(6),
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: touch ? 48 : 30),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 3),
          child: Row(
            children: [
              Icon(icon, size: 14, color: ManagementColors.waiting),
              const SizedBox(width: 6),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall,
                    ),
                    if (below.isNotEmpty)
                      Text(
                        below,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: muted,
                        ),
                      ),
                  ],
                ),
              ),
              const SizedBox(width: 6),
              if (trailing case final trailing?)
                trailing
              else if (onTap != null)
                Icon(Icons.chevron_right, size: touch ? 20 : 16, color: muted),
            ],
          ),
        ),
      ),
    );
    return onTap == null
        ? line
        : Tooltip(message: managementText(context, hint), child: line);
  }
}

/// Why nobody has to answer a question any more.
class ManagementQuestionEnded extends StatelessWidget {
  const ManagementQuestionEnded(this.ended, {super.key});
  final ManagementRoomQuestionEnded? ended;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final by = ended?.by ?? '';
    final reason = ended?.reason ?? '';
    final words = switch (ended?.how) {
      ManagementRoomQuestionEnd.withdrawn when by.isEmpty =>
        'Withdrawn: {reason}',
      ManagementRoomQuestionEnd.withdrawn => 'Withdrawn by {name}: {reason}',
      ManagementRoomQuestionEnd.notNeeded => 'Marked as not needed',
      ManagementRoomQuestionEnd.replaced => 'Asked again in a newer message',
      null => 'This question is closed.',
    };
    return ManagementText(
      words,
      values: {'name': by, 'reason': reason},
      style: theme.textTheme.bodySmall?.copyWith(
        color: theme.colorScheme.onSurfaceVariant,
      ),
    );
  }
}
