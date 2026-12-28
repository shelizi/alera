import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_close_question.dart';
import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_main_button.dart';
import 'management_transcript_line.dart';

/// Questions with choices in the group chat. Several are shown one at a time,
/// and all answers once more before they are sent, so the card stays short.
/// [onAnswer] gets the chosen positions of each question and is null when it
/// cannot be answered here.
class ManagementRoomQuestionCard extends StatefulWidget {
  const ManagementRoomQuestionCard({
    super.key,
    required this.asked,
    required this.choices,
    this.onAnswer,
    this.touch = false,
  });
  final ManagementRoomQuestions asked;

  /// Lives longer than this card, which goes away when it is scrolled out of
  /// view or another chat is shown.
  final ManagementRoomChoices choices;
  final Future<bool> Function(List<List<int>> choices)? onAnswer;
  final bool touch;

  @override
  State<ManagementRoomQuestionCard> createState() =>
      _ManagementRoomQuestionCardState();
}

class _ManagementRoomQuestionCardState
    extends State<ManagementRoomQuestionCard> {
  bool _sending = false;

  List<Set<int>> get _chosen => widget.choices.chosen;
  int get _page => widget.choices.page;
  int get _count => widget.asked.items.length;
  bool get _complete => _chosen.every((marked) => marked.isNotEmpty);

  void _show(int page) => setState(() => widget.choices.page = page);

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
    final paged = _count > 1;
    final reviews = paged && (!asked.open || _page >= _count);
    final button = !asked.open || widget.onAnswer == null
        ? null
        : paged && !reviews
        ? ManagementMainButton(
            key: const Key('management-room-next-question'),
            label: 'Next',
            icon: Icons.arrow_forward,
            color: ManagementColors.mine,
            touch: widget.touch,
            onPressed: open && _chosen[_page].isNotEmpty
                ? () => _show(_page + 1)
                : null,
          )
        : ManagementMainButton(
            key: const Key('management-room-answer'),
            label: _sending ? 'Sending…' : 'Send Answer',
            icon: Icons.arrow_upward,
            color: ManagementColors.mine,
            touch: widget.touch,
            onPressed: open && _complete ? _send : null,
          );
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
          if (paged && asked.open) ...[
            _tabs(context),
            const SizedBox(height: 8),
          ],
          if (reviews) ...[
            if (asked.open)
              ManagementText(
                'Check your answers before you send them.',
                style: muted,
              ),
            for (var at = 0; at < _count; at++) _answer(context, at, muted),
          ] else if (_count > 0)
            ..._question(context, paged ? _page : 0, muted, open),
          if (button != null)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: Padding(
                padding: const EdgeInsets.only(top: 8),
                child: button,
              ),
            )
          else if (!asked.open && asked.answers == null)
            ManagementText('This question is closed.', style: muted),
        ],
      ),
    );
  }

  List<Widget> _question(
    BuildContext context,
    int at,
    TextStyle? muted,
    bool open,
  ) {
    final item = widget.asked.items[at];
    return [
      Text(
        managementCloseQuestion(context, item.question),
        style: managementBody(context),
      ),
      if (widget.asked.open)
        ManagementText(
          item.multiple ? 'Choose one or more' : 'Choose one',
          style: muted,
        ),
      const SizedBox(height: 4),
      for (final (option, choice) in item.options.indexed)
        _option(context, at, option, choice, muted, open),
    ];
  }

  /// One for each question, and one for all answers.
  Widget _tabs(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    Widget tab(int page) {
      final shown = page == _page;
      final answered = page < _count ? _chosen[page].isNotEmpty : _complete;
      final tint = answered
          ? ManagementColors.done
          : shown
          ? colors.onSurface
          : colors.onSurfaceVariant;
      return Semantics(
        selected: shown,
        button: true,
        child: InkWell(
          key: ValueKey('management-room-question-tab-$page'),
          onTap: () => _show(page),
          borderRadius: BorderRadius.circular(6),
          child: Container(
            constraints: BoxConstraints(minHeight: widget.touch ? 40 : 28),
            padding: const EdgeInsets.symmetric(horizontal: 8),
            decoration: BoxDecoration(
              border: Border(
                bottom: BorderSide(
                  width: 2,
                  color: shown ? ManagementColors.mine : Colors.transparent,
                ),
              ),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: 4,
              children: [
                Icon(
                  answered ? Icons.check_circle : Icons.radio_button_unchecked,
                  size: 14,
                  color: tint,
                ),
                ManagementText(
                  page < _count ? 'Question {number}' : 'Review',
                  values: {'number': page + 1},
                  style: theme.textTheme.labelMedium?.copyWith(
                    color: shown ? colors.onSurface : colors.onSurfaceVariant,
                  ),
                ),
              ],
            ),
          ),
        ),
      );
    }

    return Wrap(
      spacing: 4,
      runSpacing: 4,
      children: [for (var page = 0; page <= _count; page++) tab(page)],
    );
  }

  /// A question with what was chosen, in two lines. Leads back to it.
  Widget _answer(BuildContext context, int at, TextStyle? muted) {
    final asked = widget.asked;
    final item = asked.items[at];
    final marked = (asked.answers?[at] ?? _chosen[at]).toList()..sort();
    return InkWell(
      key: ValueKey('management-room-answer-$at'),
      onTap: asked.open && !_sending ? () => _show(at) : null,
      borderRadius: BorderRadius.circular(6),
      child: Padding(
        padding: EdgeInsets.symmetric(vertical: widget.touch ? 8 : 4),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(item.question, style: muted),
            if (marked.isNotEmpty)
              Text(
                [
                  for (final option in marked)
                    if (option < item.options.length)
                      item.options[option].label,
                ].join(', '),
                style: managementBody(context)
                    .copyWith(fontWeight: FontWeight.w600),
              )
            else if (asked.open)
              ManagementText(
                'Not answered yet',
                style: managementBody(context)
                    .copyWith(color: ManagementColors.waiting),
              ),
          ],
        ),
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
