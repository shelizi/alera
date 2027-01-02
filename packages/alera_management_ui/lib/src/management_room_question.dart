import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_close_question.dart';
import 'management_bot_labels.dart';
import 'management_colors.dart';
import 'management_link_scope.dart';
import 'management_localizations.dart';
import 'management_main_button.dart';
import 'management_room_card.dart';
import 'management_room_confirm.dart';
import 'management_room_question_agent.dart';
import 'management_room_question_status.dart';
import 'management_selection.dart';
import 'management_transcript_line.dart';

/// Questions with choices in the group chat. Several are shown one at a time,
/// and all answers once more before they are sent, so the card stays short.
/// [onAnswer] gets the chosen positions of each question with what the user
/// wrote for it, and is null when it cannot be answered here.
class ManagementRoomQuestionCard extends StatefulWidget {
  const ManagementRoomQuestionCard({
    super.key,
    required this.asked,
    required this.choices,
    this.ownAnswers = false,
    this.onAnswer,
    this.onResolveBotCreation,
    this.onSendToAgent,
    this.onOpenTerminal,
    this.onDismiss,
    this.onShowAnswer,
    this.cardAnswer,
    this.answeredAt,
    this.touch = false,
    this.waiting = false,
    this.onCancelWaiting,
  });
  final ManagementRoomQuestions asked;

  /// Lives longer than this card, which goes away when it is scrolled out of
  /// view or another chat is shown.
  final ManagementRoomChoices choices;

  /// Whether the Host takes an answer in own words.
  final bool ownAnswers;
  final Future<bool> Function(List<List<int>> choices, List<String?> own)?
  onAnswer;

  /// Applies a frozen Bot draft after the user clicks one of its two buttons.
  final Future<bool> Function(bool approved)? onResolveBotCreation;

  /// Types the words of the card into the Terminal of its Agent.
  final Future<bool> Function()? onSendToAgent;

  /// Opens the Terminal of the Agent that the card is about.
  final VoidCallback? onOpenTerminal;

  /// Closes it without an answer. Gets the words for a Bot that waits for it.
  final Future<bool> Function(String text)? onDismiss;

  /// Goes to the message with which the user answered it.
  final void Function(String id)? onShowAnswer;

  /// The stored message for an answer submitted from this card. Its answer
  /// content is already shown above; this keeps its time and message actions.
  final Widget? cardAnswer;

  /// When this card sent its answer.
  final DateTime? answeredAt;
  final bool touch;

  /// Whether its answer is stored and leaves once the Host is reached.
  final bool waiting;
  final VoidCallback? onCancelWaiting;

  @override
  State<ManagementRoomQuestionCard> createState() =>
      _ManagementRoomQuestionCardState();
}

class _ManagementRoomQuestionCardState
    extends State<ManagementRoomQuestionCard> {
  bool _sending = false;

  final _writing = FocusNode();

  @override
  void dispose() {
    _writing.dispose();
    super.dispose();
  }

  List<Set<int>> get _chosen => widget.choices.chosen;
  int get _page => widget.choices.page;
  bool get _answered => widget.asked.answered;
  int get _count => widget.asked.items.length;
  bool get _complete =>
      Iterable<int>.generate(_count).every((at) => _isAnswered(at));

  /// The Host only knows the choices of its own questions.
  bool _takesOwn(int at) =>
      widget.ownAnswers &&
      !managementAsksToClose(widget.asked.items[at].question);

  /// What is written for a question, blank while it is not, or null when only
  /// choices answer it.
  String? _own(int at) => widget.asked.open
      ? _takesOwn(at) && widget.choices.other[at]
            ? widget.choices.own[at].trim()
            : null
      : widget.asked.own?[at];

  bool _isAnswered(int at) => switch (_own(at)) {
    final own? => own.isNotEmpty,
    null => _chosen[at].isNotEmpty,
  };

  void _show(int page) => setState(() => widget.choices.page = page);

  void _choose(int question, int option) => setState(() {
    final marked = _chosen[question];
    if (!widget.asked.items[question].multiple) {
      marked
        ..clear()
        ..add(option);
      widget.choices.other[question] = false;
    } else if (!marked.remove(option)) {
      marked.add(option);
    }
  });

  void _chooseOther(int question) => setState(() {
    final choices = widget.choices;
    if (widget.asked.items[question].multiple) {
      choices.other[question] = !choices.other[question];
    } else {
      _chosen[question].clear();
      choices.other[question] = true;
    }
    if (choices.other[question]) {
      // The composer has the keyboard, so the field has to take it.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _writing.requestFocus();
      });
    }
  });

  Future<void> _send() async {
    setState(() => _sending = true);
    await widget.onAnswer!(
      [for (final marked in _chosen) marked.toList()..sort()],
      [for (var at = 0; at < _count; at++) _own(at)],
    );
    if (mounted) setState(() => _sending = false);
  }

  Future<void> _resolveBotCreation(bool approved) async {
    final resolve = widget.onResolveBotCreation;
    if (resolve == null) return;
    setState(() => _sending = true);
    await resolve(approved);
    if (mounted) setState(() => _sending = false);
  }

  Future<void> _sendToAgent() async {
    setState(() => _sending = true);
    await widget.onSendToAgent!();
    if (mounted) setState(() => _sending = false);
  }

  Future<void> _decide(int option) {
    _choose(0, option);
    return _send();
  }

  Future<void> _dismiss() async {
    final words = managementText(
      context,
      'Not needed. Go on without this decision, or end the work.',
    );
    setState(() => _sending = true);
    await widget.onDismiss!(words);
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
    final botCreation = asked.botCreation;
    final canResolveBotCreation =
        botCreation != null && widget.onResolveBotCreation != null;
    final canAnswer = botCreation == null
        ? widget.onAnswer != null
        : canResolveBotCreation;
    final offline = ManagementLinkScope.offlineOf(context);
    final waiting = widget.waiting && asked.open;
    // Agreeing to an action is never stored for later.
    final held = offline && managementNeedsHostNow(asked);
    final open = asked.open && canAnswer && !_sending && !waiting;
    final paged = _count > 1;
    final reviews = paged && (!asked.open || _page >= _count);
    final confirms = asked.isConfirmation;
    // Agreeing to such a card is the press that sends its words.
    final sends = asked.agent?.send != null;
    final button = !asked.open || !canAnswer
        ? null
        : confirms && !widget.choices.other[0]
        ? ManagementConfirmButtons(
            sending: _sending,
            touch: widget.touch,
            agreeLabel: sends ? 'Send to Agent' : 'Agree',
            refuseLabel: sends ? "Don't Send" : null,
            onAgree: open && !held
                ? sends
                      ? widget.onSendToAgent == null
                            ? null
                            : _sendToAgent
                      : botCreation == null
                      ? () => _decide(0)
                      : () => _resolveBotCreation(true)
                : null,
            onRefuse: open && !held
                ? botCreation == null
                      ? () => _decide(1)
                      : () => _resolveBotCreation(false)
                : null,
            onWrite: botCreation == null && _takesOwn(0)
                ? () => _chooseOther(0)
                : null,
          )
        : paged && !reviews
        ? ManagementMainButton(
            key: const Key('management-room-next-question'),
            label: 'Next',
            icon: Icons.arrow_forward,
            color: ManagementColors.mine,
            touch: widget.touch,
            onPressed: open && _isAnswered(_page)
                ? () => _show(_page + 1)
                : null,
          )
        : ManagementMainButton(
            key: const Key('management-room-answer'),
            label: waiting && offline
                ? 'Waiting for Connection'
                : _sending || waiting
                ? 'Sending…'
                : 'Send Answer',
            icon: Icons.arrow_upward,
            color: ManagementColors.mine,
            touch: widget.touch,
            onPressed: open && _complete && !held ? _send : null,
          );
    return ManagementRoomCard(
      tint: _answered ? ManagementColors.done : null,
      // Its words can be marked and copied, answered or not.
      child: ManagementSelection(
        mouseOnly: widget.touch,
        child: ManagementJoinedText(
          join: ManagementTextJoin.lines,
          child: _content(context, [
            if (!asked.open) ...[
              ManagementQuestionStatus(asked, answeredAt: widget.answeredAt),
              const SizedBox(height: 8),
            ],
            // Above the question, which stays in view while this is folded.
            if (asked.details case final details?)
              ManagementRoomCardNote(details, touch: widget.touch),
            if (paged && asked.open) ...[
              SelectionContainer.disabled(child: _tabs(context)),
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
            if (asked.agent case final agent?)
              ManagementQuestionAgentBlock(
                agent,
                touch: widget.touch,
                onOpenTerminal: widget.onOpenTerminal,
              ),
            if (asked.answeredBy case (:final id, :final text?)
                when asked.answered)
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: ManagementQuestionReply(
                  text,
                  touch: widget.touch,
                  onShow: switch (widget.onShowAnswer) {
                    final show? => () => show(id),
                    null => null,
                  },
                ),
              ),
            ?widget.cardAnswer,
            if (asked.open && botCreation != null && !canResolveBotCreation)
              Padding(
                padding: const EdgeInsets.only(top: 6),
                child: ManagementText(
                  'A user with room control must confirm this Bot setup.',
                  style: muted,
                ),
              ),
            if (asked.open && canAnswer && held)
              Padding(
                padding: const EdgeInsets.only(top: 6),
                child: ManagementText(
                  'Connect to the host to confirm this.',
                  style: muted,
                ),
              ),
            if (button != null)
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: SelectionContainer.disabled(
                  child: Wrap(
                    spacing: 8,
                    runSpacing: 4,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      button,
                      if (confirms && widget.choices.other[0])
                        _quiet(
                          'management-room-write-back',
                          'Back',
                          () => setState(() => widget.choices.other[0] = false),
                        ),
                      if (waiting && offline && widget.onCancelWaiting != null)
                        _quiet(
                          'management-room-cancel-answer',
                          'Cancel',
                          widget.onCancelWaiting!,
                        ),
                      if (widget.onDismiss != null &&
                          botCreation == null &&
                          !waiting)
                        _quiet(
                          'management-room-dismiss',
                          'Not Needed',
                          offline ? null : _dismiss,
                        ),
                    ],
                  ),
                ),
              ),
          ]),
        ),
      ),
    );
  }

  Widget _content(BuildContext context, List<Widget> children) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: children,
  );

  Widget _quiet(String key, String label, VoidCallback? onPressed) =>
      TextButton(
        key: Key(key),
        style: TextButton.styleFrom(
          minimumSize: Size(0, widget.touch ? 44 : 32),
          padding: const EdgeInsets.symmetric(horizontal: 10),
          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          foregroundColor: Theme.of(context).colorScheme.onSurfaceVariant,
        ),
        onPressed: _sending ? null : onPressed,
        child: ManagementText(label),
      );

  List<Widget> _question(
    BuildContext context,
    int at,
    TextStyle? muted,
    bool open,
  ) {
    final item = widget.asked.items[at];
    final affects = widget.asked.affects;
    final confirmation = widget.asked.isConfirmation;
    final bot = widget.asked.botCreation;
    // Buttons take the place of the two choices.
    final asks = confirmation && widget.asked.open;
    // They stay in their place when it is settled.
    final settled = confirmation && !widget.asked.open
        ? Padding(
            padding: const EdgeInsets.only(top: 8),
            child: SelectionContainer.disabled(
              child: ManagementConfirmAnswer(
                options: widget.asked.agent?.send == null
                    ? item.options
                    : const [
                        (label: 'Send to Agent', description: ''),
                        (label: "Don't Send", description: ''),
                      ],
                chosen: widget.asked.answers?[at] ?? const {},
                touch: widget.touch,
              ),
            ),
          )
        : null;
    if (bot != null) {
      final model = bot.model ?? managementText(context, 'Agent Default');
      final effort = bot.effort ?? managementText(context, 'Agent Default');
      final answers = widget.asked.answers?.firstOrNull;
      return [
        ManagementText(
          'Bot Setup Preview',
          style: managementRoomCardTitle(context),
        ),
        ManagementText('Name: {value}', values: {'value': bot.name}),
        ManagementText(
          bot.purpose.isEmpty
              ? 'Purpose / Instructions: None.'
              : 'Purpose / Instructions: {value}',
          values: {'value': bot.purpose},
        ),
        ManagementText(
          'Agent: {value}',
          values: {'value': managementBotProviderName(bot.provider)},
        ),
        ManagementText('Model: {value}', values: {'value': model}),
        ManagementText('Thinking Level: {value}', values: {'value': effort}),
        ManagementText(
          'Avatar: {value}',
          values: {
            'value': managementText(
              context,
              managementBotAvatarName(bot.avatar),
            ),
          },
        ),
        if (answers?.contains(0) == true)
          const ManagementText('Bot Created.')
        else if (answers?.contains(1) == true)
          const ManagementText('Bot Creation Cancelled.'),
        ?settled,
      ];
    }
    return [
      Text(
        managementCloseQuestion(context, item.question),
        style: managementRoomCardTitle(context),
      ),
      if (affects != null)
        Padding(
          padding: const EdgeInsets.only(top: 8),
          child: ManagementRoomCardNote(
            managementText(context, 'Affects: {text}', {'text': affects}),
            touch: widget.touch,
          ),
        ),
      if (widget.asked.open && !asks)
        ManagementText(
          item.multiple ? 'Choose one or more' : 'Choose one',
          style: muted,
        ),
      const SizedBox(height: 4),
      ?settled,
      for (final (option, choice)
          in settled != null || asks && widget.onAnswer != null
              ? const <(int, ManagementRoomOption)>[]
              : item.options.indexed)
        _option(context, at, option, choice, muted, open),
      if (widget.asked.open ? _takesOwn(at) : _own(at) != null)
        ..._other(context, at, muted, open),
    ];
  }

  /// The last choice of every question, below which the user writes.
  List<Widget> _other(
    BuildContext context,
    int at,
    TextStyle? muted,
    bool open,
  ) {
    final own = _own(at);
    final confirms = widget.asked.isConfirmation && widget.asked.open;
    return [
      if (!confirms)
        _choice(
          context,
          key: ValueKey('management-room-other-$at'),
          multiple: widget.asked.items[at].multiple,
          marked: own != null,
          label: widget.asked.open
              ? managementText(context, 'Other')
              : own ?? '',
          description: widget.asked.open
              ? ''
              : managementText(context, 'Your Own Answer'),
          muted: muted,
          onTap: open ? () => _chooseOther(at) : null,
        ),
      if (widget.asked.open && own != null)
        Padding(
          padding: const EdgeInsets.fromLTRB(34, 2, 8, 4),
          child: TextFormField(
            key: ValueKey('management-room-own-$at'),
            initialValue: widget.choices.own[at],
            enabled: open,
            focusNode: _writing,
            minLines: 1,
            maxLines: 5,
            inputFormatters: [LengthLimitingTextInputFormatter(1000)],
            // Room for the button below, so a keyboard covers neither.
            scrollPadding: const EdgeInsets.fromLTRB(20, 20, 20, 72),
            style: managementBody(context),
            decoration: InputDecoration(
              isDense: true,
              border: const OutlineInputBorder(),
              hintText: managementText(context, 'Your Own Answer'),
              helperText: own.isEmpty
                  ? managementText(context, 'Write your answer to go on.')
                  : null,
              helperStyle: muted?.copyWith(color: ManagementColors.waiting),
              helperMaxLines: 2,
            ),
            onChanged: (text) => setState(() => widget.choices.own[at] = text),
          ),
        ),
    ];
  }

  /// One for each question, and one for all answers.
  Widget _tabs(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    Widget tab(int page) {
      final shown = page == _page;
      final answered = page < _count ? _isAnswered(page) : _complete;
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
    final marked =
        (asked.open ? _chosen[at] : asked.answers?[at] ?? const <int>{})
            .toList()
          ..sort();
    final own = _own(at);
    final missing = own != null && own.isEmpty;
    final given = Text(
      [
        for (final option in marked)
          if (option < item.options.length) item.options[option].label,
        if (own != null) '${managementText(context, 'Other')}: $own',
      ].join(', '),
      style: managementBody(context).copyWith(fontWeight: FontWeight.w600),
    );
    return InkWell(
      key: ValueKey('management-room-answer-$at'),
      onTap: asked.open && !_sending ? () => _show(at) : null,
      borderRadius: BorderRadius.circular(6),
      child: DefaultSelectionStyle.merge(
        mouseCursor: asked.open && !_sending ? SystemMouseCursors.click : null,
        child: Padding(
          padding: EdgeInsets.symmetric(vertical: widget.touch ? 8 : 4),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(item.question, style: muted),
              if (!missing && (marked.isNotEmpty || own != null))
                _answered
                    ? Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 6,
                        children: [
                          const Padding(
                            padding: EdgeInsets.only(top: 2),
                            child: Icon(
                              Icons.check_circle,
                              size: 16,
                              color: ManagementColors.mine,
                            ),
                          ),
                          Expanded(child: given),
                        ],
                      )
                    : given
              else if (asked.open)
                ManagementText(
                  missing
                      ? 'Other is chosen, but nothing is written yet'
                      : 'Not answered yet',
                  style: managementBody(context)
                      .copyWith(color: ManagementColors.waiting),
                ),
            ],
          ),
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
    final item = widget.asked.items[question];
    // Only the Host writes these. Words of an Agent stay as they are.
    final closes =
        widget.asked.isConfirmation || managementAsksToClose(item.question);
    String shown(String text) => closes ? managementText(context, text) : text;
    final marked =
        widget.asked.answers?[question].contains(option) ??
        widget.asked.open && _chosen[question].contains(option);
    return _choice(
      context,
      key: ValueKey('management-room-choice-$question-$option'),
      multiple: item.multiple,
      marked: marked,
      label: shown(choice.label),
      description: shown(choice.description),
      muted: muted,
      onTap: open ? () => _choose(question, option) : null,
    );
  }

  Widget _choice(
    BuildContext context, {
    required Key key,
    required bool multiple,
    required bool marked,
    required String label,
    required String description,
    required TextStyle? muted,
    required VoidCallback? onTap,
  }) {
    final colors = Theme.of(context).colorScheme;
    final settled = !widget.asked.open;
    final body = managementBody(context);
    final row = Semantics(
      checked: marked,
      inMutuallyExclusiveGroup: !multiple,
      child: InkWell(
        key: key,
        onTap: onTap,
        borderRadius: BorderRadius.circular(6),
        child: DefaultSelectionStyle.merge(
          mouseCursor: onTap == null ? null : SystemMouseCursors.click,
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
            decoration: settled && marked
                ? BoxDecoration(
                    color: ManagementColors.mine.withValues(alpha: 0.12),
                    borderRadius: BorderRadius.circular(6),
                  )
                : null,
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Icon(
                  multiple
                      ? (marked
                            ? Icons.check_box
                            : Icons.check_box_outline_blank)
                      : (marked
                            ? settled
                                  ? Icons.check_circle
                                  : Icons.radio_button_checked
                            : Icons.radio_button_unchecked),
                  size: 18,
                  color: marked
                      ? ManagementColors.mine
                      : colors.onSurfaceVariant,
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        label,
                        style: settled && marked
                            ? body.copyWith(fontWeight: FontWeight.w600)
                            : body,
                      ),
                      if (description.isNotEmpty)
                        Text(description, style: muted),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    // What was not chosen must not look as if it could still be.
    return settled && !marked ? Opacity(opacity: 0.45, child: row) : row;
  }
}
