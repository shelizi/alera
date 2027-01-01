import 'package:alera_management/alera_management.dart';
import 'package:alera_shared/chat_card_words.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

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

/// Copies the words of one thing that waits, from the menu of the right button.
/// A press on the line leads somewhere, so its words are not marked with the
/// mouse. A finger gets no menu.
class ManagementWaitingCopy extends StatelessWidget {
  const ManagementWaitingCopy({
    super.key,
    required this.words,
    required this.child,
  });
  final List<String> words;
  final Widget child;

  Future<void> _menu(BuildContext context, Offset at) async {
    final screen = Overlay.of(context).context.findRenderObject()! as RenderBox;
    final copy = await showMenu<bool>(
      context: context,
      position: RelativeRect.fromRect(
        screen.globalToLocal(at) & Size.zero,
        Offset.zero & screen.size,
      ),
      items: const [PopupMenuItem(value: true, child: ManagementText('Copy'))],
    );
    if (copy != true) return;
    final text = words.where((part) => part.isNotEmpty).join('\n');
    await Clipboard.setData(ClipboardData(text: text));
  }

  @override
  Widget build(BuildContext context) => GestureDetector(
    behavior: HitTestBehavior.opaque,
    onSecondaryTapUp: (details) => _menu(context, details.globalPosition),
    child: child,
  );
}

/// The first line of what is asked, in the language of the app.
String managementQuestionTitle(BuildContext context, ManagementRoomMessage it) {
  final first = it.question?.items.firstOrNull?.question ?? it.text;
  return managementCloseQuestion(
    context,
    chatCardWords(first).trim().split('\n').first,
  );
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
    return ManagementWaitingCopy(
      words: [title, below],
      child: onTap == null
          ? line
          : Tooltip(message: managementText(context, hint), child: line),
    );
  }
}
