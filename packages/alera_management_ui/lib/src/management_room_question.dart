import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_close_question.dart';
import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_main_button.dart';
import 'management_transcript_line.dart';

/// A question with choices in the group chat. [onAnswer] gets the chosen
/// positions of each question and is null when it cannot be answered here.
class ManagementRoomQuestionCard extends StatefulWidget {
  const ManagementRoomQuestionCard({
    super.key,
    required this.asked,
    this.onAnswer,
    this.touch = false,
  });
  final ManagementRoomQuestions asked;
  final Future<bool> Function(List<List<int>> choices)? onAnswer;
  final bool touch;

  @override
  State<ManagementRoomQuestionCard> createState() =>
      _ManagementRoomQuestionCardState();
}

class _ManagementRoomQuestionCardState
    extends State<ManagementRoomQuestionCard> {
  late final List<Set<int>> _chosen = [
    for (final _ in widget.asked.items) <int>{},
  ];
  bool _sending = false;

  void _choose(int question, int option) => setState(() {
    final marked = _chosen[question];
    if (!widget.asked.items[question].multiple) {
      marked
        ..clear()
        ..add(option);
    } else if (!marked.remove(option)) {
      marked.add(option);
    }
  });

  Future<void> _send() async {
    setState(() => _sending = true);
    await widget.onAnswer!([
      for (final marked in _chosen) marked.toList()..sort(),
    ]);
    if (mounted) setState(() => _sending = false);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final asked = widget.asked;
    final open = asked.open && widget.onAnswer != null && !_sending;
    return Container(
      margin: const EdgeInsets.only(left: 20, top: 4),
      padding: const EdgeInsets.all(12),
      constraints: const BoxConstraints(maxWidth: 560),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: colors.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final (at, item) in asked.items.indexed) ...[
            if (at > 0) const SizedBox(height: 12),
            Text(
              managementCloseQuestion(context, item.question),
              style: managementBody(context),
            ),
            if (asked.open)
              ManagementText(
                item.multiple ? 'Choose one or more' : 'Choose one',
                style: muted,
              ),
            const SizedBox(height: 4),
            for (final (option, choice) in item.options.indexed)
              _option(context, at, option, choice, muted, open),
          ],
          if (asked.open && widget.onAnswer != null)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: Padding(
                padding: const EdgeInsets.only(top: 8),
                child: ManagementMainButton(
                  key: const Key('management-room-answer'),
                  label: _sending ? 'Sending…' : 'Send Answer',
                  icon: Icons.arrow_upward,
                  color: ManagementColors.mine,
                  touch: widget.touch,
                  onPressed:
                      open && _chosen.every((marked) => marked.isNotEmpty)
                      ? _send
                      : null,
                ),
              ),
            )
          else if (!asked.open && asked.answers == null)
            ManagementText('This question is closed.', style: muted),
        ],
      ),
    );
  }

  Widget _option(
    BuildContext context,
    int question,
    int option,
    ManagementRoomOption choice,
    TextStyle? muted,
    bool open,
  ) {
    final colors = Theme.of(context).colorScheme;
    final item = widget.asked.items[question];
    // Only the Host writes these. Words of an Agent stay as they are.
    final closes = managementAsksToClose(item.question);
    String shown(String text) => closes ? managementText(context, text) : text;
    final marked =
        widget.asked.answers?[question].contains(option) ??
        widget.asked.open && _chosen[question].contains(option);
    return Semantics(
      checked: marked,
      inMutuallyExclusiveGroup: !item.multiple,
      child: InkWell(
        key: ValueKey('management-room-choice-$question-$option'),
        onTap: open ? () => _choose(question, option) : null,
        borderRadius: BorderRadius.circular(6),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(
                item.multiple
                    ? (marked ? Icons.check_box : Icons.check_box_outline_blank)
                    : (marked
                          ? Icons.radio_button_checked
                          : Icons.radio_button_unchecked),
                size: 18,
                color: marked ? ManagementColors.mine : colors.onSurfaceVariant,
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(shown(choice.label), style: managementBody(context)),
                    if (choice.description.isNotEmpty)
                      Text(shown(choice.description), style: muted),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
