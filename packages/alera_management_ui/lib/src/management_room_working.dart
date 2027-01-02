import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_assignment_card.dart';
import 'management_busy_motion.dart';
import 'management_colors.dart';
import 'management_link_scope.dart';
import 'management_localizations.dart';
import 'management_markdown.dart';
import 'management_room_status_item.dart';
import 'management_room_chain.dart';
import 'management_room_waiting.dart';
import 'management_room_work.dart';
import 'management_transcript_line.dart';

/// A finished work that its Bot, or the user, still checks.
typedef ManagementRoomReport = ({
  ManagementAssignment item,
  String place,

  /// Shows its card in the chat.
  VoidCallback open,
});

/// A kind of thing that the line counts. Each can be listed alone.
enum _Part {
  waiting,
  quota,
  working,
  checking,
  unchecked,
  open,
  own,

  /// The four kinds of finished work, which a phone counts as one.
  review,
  others,
  todos;

  bool get reported =>
      this == checking || this == unchecked || this == open || this == own;
}

/// Everyone who works, above the composer, so a silent Agent does not look
/// like one that got nothing. One line until it is opened, however many there
/// are. Finished work that is not checked yet follows, and keeps the line there when
/// nobody works. A part of the line lists its kind alone, the button behind
/// them lists all. Only the button of a row leaves the chat. A phone keeps the
/// line in one row, mostly of icons and numbers.
class ManagementRoomWorking extends StatefulWidget {
  const ManagementRoomWorking({
    super.key,
    required this.busy,
    this.questions = const [],
    this.settledCard,
    this.approvals = const [],
    this.reports = const [],
    this.openBoard,
    this.touch = false,
    this.askLead,
    this.handNow,
    this.isAsking,
    this.otherAgentsSection,
    this.hasOtherAgents = false,
    this.leadTodoCount = 0,
    this.leadTodoDone = 0,
    this.leadTodoRows,
  });

  /// Asks the lead to check a report. Null for whoever may only read.
  final ValueChanged<ManagementAssignment>? askLead;

  /// Ends the wait of a report that waits to be merged.
  final ValueChanged<ManagementAssignment>? handNow;
  final bool Function(String worker)? isAsking;
  final List<ManagementRoomWork> busy;

  /// What waits for the user comes first, also when nobody works.
  final List<ManagementRoomWaitingQuestion> questions;

  /// The card of a question that no longer waits, to look back at it.
  final Widget? Function(String id)? settledCard;
  final List<ManagementRoomWaitingApproval> approvals;
  final List<ManagementRoomReport> reports;

  /// Running Agents not in the chat yet, shown below chat work without
  /// affecting the working count.
  final Widget? otherAgentsSection;
  final bool hasOtherAgents;

  /// The lead's ordered todo list, included at the end of this room tray.
  final int leadTodoCount;
  final int leadTodoDone;
  final Widget? leadTodoRows;

  /// Shows all work. Null while it is shown, and for an older Host.
  final VoidCallback? openBoard;
  final bool touch;

  @override
  State<ManagementRoomWorking> createState() => _ManagementRoomWorkingState();
}

class _ManagementRoomWorkingState extends State<ManagementRoomWorking>
    with WidgetsBindingObserver {
  bool _open = false;

  /// The one kind the open list shows, or null for all.
  _Part? _only;

  /// The question whose card shows in the list, and the ones around it.
  final _chain = ManagementRoomQuestionChain();

  List<String> get _waitingIds => [
    for (final one in widget.questions)
      if (one.card != null) one.message.id,
  ];

  @override
  void didUpdateWidget(ManagementRoomWorking old) {
    super.didUpdateWidget(old);
    _chain.update(_waitingIds);
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  void _leave(VoidCallback open) {
    // The list would cover the card on a phone.
    if (widget.touch) {
      setState(() {
        _open = false;
        _only = null;
      });
    }
    open();
  }

  /// The keyboard of a phone came or went.
  @override
  void didChangeMetrics() {
    if (_open && widget.touch) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final small = theme.textTheme.bodySmall;
    final muted = theme.colorScheme.onSurfaceVariant;
    final reports = widget.reports;
    // What waits for the user, who asks the lead, or ends it without one.
    final open = [
      ...reports.where((report) => report.item.leadCheck?.name == 'open'),
    ];
    final own = [
      ...reports.where(
        (report) => report.item.waitsForUser && !open.contains(report),
      ),
    ];
    final (checking, unchecked) = (
      <ManagementRoomReport>[],
      <ManagementRoomReport>[],
    );
    for (final report in reports.where((one) => !one.item.waitsForUser)) {
      final now = report.item.leadCheck == ManagementLeadCheck.checking;
      (now ? checking : unchecked).add(report);
    }
    final undecided = own.isNotEmpty || open.isNotEmpty;
    final questions = widget.questions;
    final approvals = widget.approvals;
    // The question of an Agent is there with its choices already.
    final asked = {for (final one in questions) one.message.assignmentId};
    final waiting = [
      for (final one in widget.busy)
        if (one.waits && (one.item == null || !asked.contains(one.item!.id)))
          one,
    ];
    final quotaPaused = [...widget.busy.where((one) => one.quotaPaused)];
    final busy = [
      ...widget.busy.where(
        (one) => !one.waits && !one.quotaPaused && !one.handedOver,
      ),
    ];
    final waits = questions.length + approvals.length + waiting.length;
    final working = busy.length;
    final hasTodos = widget.leadTodoCount > 0;
    final only = working == 1 && waits == 0 ? busy.single : null;
    // One thing alone says what it is about.
    final about = waits != 1 || working > 0
        ? const <String>[]
        : questions.isNotEmpty
        ? [
            questions.single.message.authorName,
            managementQuestionTitle(context, questions.single.message),
          ]
        : approvals.isNotEmpty
        ? [approvals.single.bot.name, approvals.single.bot.title]
        : [waiting.single.name, waiting.single.title];
    final since =
        only?.since ??
        (waits == 1 && working == 0 ? waiting.firstOrNull?.since : null);
    TextSpan count(String sentence, int count, [Color? color]) => TextSpan(
      text: managementText(context, sentence, {'count': count}),
      style: color == null ? null : TextStyle(color: color),
    );
    final compact = widget.touch;
    final parts = <(_Part, List<TextSpan>)>[
      if (waits > 0)
        (
          _Part.waiting,
          [
            count(
              compact ? 'To Confirm {count}' : '{count} Waiting for You',
              waits,
              ManagementColors.waiting,
            ),
            for (final word in about)
              if (word.isNotEmpty) TextSpan(text: word),
          ],
        ),
      if (working > 0)
        (
          _Part.working,
          [
            if (only != null) ...[
              for (final word in [only.name, only.title])
                if (word.isNotEmpty) TextSpan(text: word),
              TextSpan(
                text: managementText(context, 'Working'),
                style: const TextStyle(color: ManagementColors.working),
              ),
            ] else if (compact)
              TextSpan(text: '$working')
            else
              count('{count} Working', working, ManagementColors.working),
          ],
        ),
      if (quotaPaused.isNotEmpty)
        (
          _Part.quota,
          [
            if (compact)
              TextSpan(
                text: '${quotaPaused.length}',
                style: const TextStyle(color: ManagementColors.waiting),
              )
            else
              count(
                '{count} Waiting for Quota Reset',
                quotaPaused.length,
                ManagementColors.waiting,
              ),
          ],
        ),
      if (compact && reports.isNotEmpty)
        (_Part.review, [TextSpan(text: '${reports.length}')]),
      if (!compact && checking.isNotEmpty)
        (
          _Part.checking,
          [
            count(
              'The Lead Is Checking {count}',
              checking.length,
              ManagementColors.working,
            ),
          ],
        ),
      if (!compact && unchecked.isNotEmpty)
        (
          _Part.unchecked,
          [count('{count} Waiting for the Lead to Check', unchecked.length)],
        ),
      if (!compact && open.isNotEmpty)
        (
          _Part.open,
          [
            count(
              '{count} Not Checked Yet',
              open.length,
              ManagementColors.done,
            ),
          ],
        ),
      if (!compact && own.isNotEmpty)
        (
          _Part.own,
          [
            count(
              '{count} Not Marked as Done',
              own.length,
              ManagementColors.done,
            ),
          ],
        ),
    ];
    if (parts.isEmpty && widget.hasOtherAgents) {
      parts.add((
        _Part.others,
        [TextSpan(text: managementText(context, 'Other Running Agents'))],
      ));
    }
    final todos = {'done': widget.leadTodoDone, 'count': widget.leadTodoCount};
    if (hasTodos) {
      parts.add((
        _Part.todos,
        [
          TextSpan(
            text: compact
                ? '${widget.leadTodoDone}/${widget.leadTodoCount}'
                : managementText(context, 'Lead Todo {done}/{count}', todos),
          ),
        ],
      ));
    }
    // A kind that is gone takes its list with it.
    if (_only != null && !parts.any((part) => part.$1 == _only)) {
      _only = null;
      _open = false;
    }
    bool shows(_Part part) =>
        _only == null ||
        _only == part ||
        (_only == _Part.review && part.reported);
    final current = _chain.current;
    final cards = {for (final one in questions) one.message.id: one.card};
    // A settled one that is not loaded any more is left out.
    final chain = [
      for (final id in _chain.ids)
        if (cards[id] != null || widget.settledCard?.call(id) != null) id,
    ];
    final answering = shows(_Part.waiting) && current != null;
    final all = _open && _only == null;
    // What a phone calls the list of one kind, at its top.
    final title = switch (compact ? _only : null) {
      _Part.waiting => ('Waiting for You ({count})', {'count': waits}),
      _Part.quota => ('Waiting for Quota Reset', const <String, Object?>{}),
      _Part.working => ('Working', const <String, Object?>{}),
      _Part.review => (
        'Waiting for Review ({count})',
        {'count': reports.length},
      ),
      _Part.others => ('Other Running Agents', const <String, Object?>{}),
      _Part.todos => ('Lead Todo {done}/{count}', todos),
      _ => null,
    };
    final board = widget.openBoard == null
        ? null
        : TextButton(
            key: const Key('management-room-board'),
            style: TextButton.styleFrom(
              visualDensity: widget.touch
                  ? VisualDensity.standard
                  : VisualDensity.compact,
              padding: const EdgeInsets.symmetric(horizontal: 8),
              minimumSize: Size(0, widget.touch ? 40 : 26),
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              textStyle: theme.textTheme.labelMedium,
            ),
            // The board of a phone needs the room of the open list.
            onPressed: compact
                ? () {
                    setState(() {
                      _open = false;
                      _only = null;
                    });
                    widget.openBoard!();
                  }
                : widget.openBoard,
            child: const ManagementText('Board'),
          );
    void show(_Part kind, bool selected) => setState(() {
      _open = !selected;
      _only = selected ? null : kind;
    });
    Widget part(_Part kind, List<TextSpan> words, double most) {
      final selected = _open && _only == kind;
      final timed = only != null ? _Part.working : _Part.waiting;
      return ConstrainedBox(
        constraints: BoxConstraints(maxWidth: most),
        child: Tooltip(
          message: managementText(
            context,
            selected ? 'Collapse' : 'Show Only This Kind',
          ),
          child: Semantics(
            button: true,
            selected: selected,
            expanded: selected,
            child: InkWell(
              key: Key('management-room-working-${kind.name}'),
              onTap: () => show(kind, selected),
              borderRadius: BorderRadius.circular(6),
              child: Container(
                constraints: BoxConstraints(minHeight: widget.touch ? 40 : 24),
                padding: const EdgeInsets.symmetric(horizontal: 6),
                decoration: BoxDecoration(
                  color: selected
                      ? theme.colorScheme.onSurface.withValues(alpha: 0.12)
                      : null,
                  borderRadius: BorderRadius.circular(6),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Flexible(
                      child: Text.rich(
                        TextSpan(
                          children: [
                            for (final (index, word) in words.indexed) ...[
                              if (index > 0) const TextSpan(text: ' · '),
                              word,
                            ],
                          ],
                        ),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: small?.copyWith(color: muted),
                      ),
                    ),
                    if (kind == _Part.working && !widget.touch) ...[
                      const SizedBox(width: 6),
                      const ManagementBusyDots(color: ManagementColors.working),
                    ],
                    if (kind == timed)
                      if (since case final since?) ...[
                        const SizedBox(width: 6),
                        ManagementElapsed(since: since),
                      ],
                  ],
                ),
              ),
            ),
          ),
        ),
      );
    }

    Widget item(_Part kind, List<TextSpan> words) {
      final selected = _open && _only == kind;
      // One waiting or working thing alone says what it is about, and an
      // open list of other Agents has no count to show.
      final long =
          kind == _Part.waiting ||
          (kind == _Part.working && only != null) ||
          (kind == _Part.others && parts.length == 1);
      final label = switch (kind) {
        _Part.waiting when about.isEmpty => managementText(
          context,
          '{count} Waiting for You',
          {'count': waits},
        ),
        _Part.working when only == null => managementText(
          context,
          '{count} Working',
          {'count': working},
        ),
        _Part.quota => managementText(
          context,
          '{count} Waiting for Quota Reset',
          {'count': quotaPaused.length},
        ),
        _Part.review => managementText(context, '{count} Waiting for Review', {
          'count': reports.length,
        }),
        _Part.todos => managementText(
          context,
          'Lead Todo {done}/{count}',
          todos,
        ),
        _ => [for (final word in words) word.toPlainText()].join(' · '),
      };
      return ManagementRoomStatusItem(
        key: Key('management-room-working-${kind.name}'),
        label: label,
        selected: selected,
        onTap: () => show(kind, selected),
        icon: switch (kind) {
          _Part.waiting => const ManagementBusySign(waits: true),
          _Part.quota => const Icon(
            Icons.schedule_outlined,
            size: 14,
            color: ManagementColors.waiting,
          ),
          _Part.working => const ManagementBusySign(waits: false),
          _Part.others => Icon(
            Icons.smart_toy_outlined,
            size: 14,
            color: muted,
          ),
          _Part.todos => Icon(Icons.checklist, size: 14, color: muted),
          _ => Icon(
            Icons.fact_check_outlined,
            size: 14,
            color: undecided ? ManagementColors.done : muted,
          ),
        },
        words: long || kind != _Part.others ? words : const [],
        flexible: long,
        since: kind == (only != null ? _Part.working : _Part.waiting)
            ? since
            : null,
      );
    }

    final everything = Semantics(
      button: true,
      expanded: all,
      child: InkWell(
        key: const Key('management-room-working-all'),
        onTap: () => setState(() {
          _open = !all;
          _only = null;
        }),
        borderRadius: BorderRadius.circular(6),
        child: Container(
          constraints: BoxConstraints(
            minHeight: widget.touch ? 40 : 24,
            minWidth: widget.touch ? 40 : 0,
          ),
          padding: const EdgeInsets.symmetric(horizontal: 6),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              if (!compact)
                Flexible(
                  child: ManagementText(
                    all ? 'Collapse' : 'Expand All',
                    maxLines: 1,
                    style: theme.textTheme.labelMedium?.copyWith(
                      color: ManagementColors.link,
                    ),
                  ),
                ),
              Icon(
                all ? Icons.expand_more : Icons.expand_less,
                size: widget.touch ? 22 : 16,
                color: ManagementColors.link,
                semanticLabel: compact
                    ? managementText(context, all ? 'Collapse' : 'Expand All')
                    : null,
              ),
            ],
          ),
        ),
      ),
    );

    // The keyboard of a phone leaves little of the chat. The view tells of it
    // even where a sheet has already made room for it.
    final typing = widget.touch && View.of(context).viewInsets.bottom > 0;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          // Lower where the chat has less room left than the list wants.
          if (_open)
            Flexible(
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  maxHeight: switch ((answering, typing)) {
                    (true, true) => 220,
                    (true, false) => math.min(
                      360,
                      MediaQuery.sizeOf(context).height * 0.4,
                    ),
                    (false, true) => 88,
                    // The composer needs its place on a small phone too.
                    (false, false) =>
                      widget.touch
                          ? math.min(
                              200,
                              MediaQuery.sizeOf(context).height * 0.2,
                            )
                          : 200,
                  },
                ),
                child: ListView(
                  key: const Key('management-room-working-list'),
                  shrinkWrap: true,
                  padding: EdgeInsets.zero,
                  children: [
                    // The board is reached from the open list of a phone.
                    if (compact && (title != null || board != null))
                      Row(
                        children: [
                          Expanded(
                            child: title == null
                                ? const SizedBox.shrink()
                                : _Section(title.$1, title.$2),
                          ),
                          ?board,
                        ],
                      ),
                    if (waits > 0 && shows(_Part.waiting) && title == null)
                      _Section('Waiting for You ({count})', {'count': waits}),
                    for (final question
                        in shows(_Part.waiting)
                            ? questions
                            : const <ManagementRoomWaitingQuestion>[])
                      ManagementRoomWaitingQuestionRow(
                        key: ValueKey(
                          'management-waiting-${question.message.id}',
                        ),
                        question: question,
                        answering: question.message.id == current,
                        touch: widget.touch,
                        onAnswer: () => setState(
                          () => _chain.toggle(question.message.id, _waitingIds),
                        ),
                        onOpen: () => _leave(question.open),
                      ),
                    if (answering)
                      Padding(
                        key: const ValueKey('management-waiting-chain'),
                        padding: const EdgeInsets.fromLTRB(0, 0, 6, 8),
                        child: ManagementRoomChainCard(
                          ids: chain,
                          current: current,
                          advances: _chain.advances,
                          touch: widget.touch,
                          onShow: (id) =>
                              setState(() => _chain.show(id, _waitingIds)),
                          child: switch (cards[current]) {
                            final card? => Builder(builder: card),
                            null =>
                              widget.settledCard?.call(current) ??
                                  const SizedBox.shrink(),
                          },
                        ),
                      ),
                    for (final approval
                        in shows(_Part.waiting)
                            ? approvals
                            : const <ManagementRoomWaitingApproval>[])
                      ManagementRoomWaitingApprovalRow(
                        key: ValueKey('management-waiting-${approval.bot.id}'),
                        approval: approval,
                        touch: widget.touch,
                      ),
                    if (shows(_Part.waiting))
                      for (final one in waiting)
                        ManagementWaitingCopy(
                          words: [
                            [
                              one.name,
                              one.title,
                            ].where((part) => part.isNotEmpty).join(' · '),
                          ],
                          child: ManagementRoomWorkRow(
                            work: one,
                            touch: widget.touch,
                          ),
                        ),
                    if (shows(_Part.working)) ...[
                      if (busy.isNotEmpty &&
                          (waits > 0 ||
                              quotaPaused.isNotEmpty ||
                              reports.isNotEmpty) &&
                          !(compact && _only == _Part.working))
                        const _Section('Working'),
                      for (final one in busy)
                        ManagementRoomWorkRow(work: one, touch: widget.touch),
                    ],
                    if (shows(_Part.quota) && quotaPaused.isNotEmpty) ...[
                      if (!(compact && _only == _Part.quota))
                        const _Section('Waiting for Quota Reset'),
                      for (final one in quotaPaused)
                        ManagementRoomWorkRow(work: one, touch: widget.touch),
                    ],
                    for (final (kind, label, some) in [
                      (_Part.checking, 'The Lead Is Checking', checking),
                      (
                        _Part.unchecked,
                        'Waiting for the Lead to Check',
                        unchecked,
                      ),
                      (_Part.open, 'Not Checked Yet', open),
                      (_Part.own, 'Not Marked as Done', own),
                    ]) ...[
                      if (some.isNotEmpty && shows(kind)) _Section(label),
                      for (final report
                          in shows(kind)
                              ? some
                              : const <ManagementRoomReport>[])
                        _ReportRow(
                          key: ValueKey(
                            'management-room-report-${report.item.id}',
                          ),
                          report: report,
                          touch: widget.touch,
                          askLead: identical(some, open)
                              ? widget.askLead
                              : null,
                          handNow: widget.handNow,
                          asking:
                              widget.isAsking?.call(report.item.id) ?? false,
                          onTap: () => _leave(report.open),
                        ),
                    ],
                    if (shows(_Part.others))
                      if (widget.otherAgentsSection case final other?) other,
                    if (hasTodos && shows(_Part.todos)) ...[
                      if (!(compact && _only == _Part.todos))
                        _Section('Lead Todo {done}/{count}', todos),
                      if (widget.leadTodoRows case final rows?) rows,
                    ],
                  ],
                ),
              ),
            ),
          ManagementBusyGround(
            color: working > 0 || checking.isNotEmpty
                ? ManagementColors.working
                : waits > 0
                ? ManagementColors.waiting
                : undecided
                ? ManagementColors.done
                : muted,
            moves: working > 0 || checking.isNotEmpty,
            child: Row(
              children: [
                Expanded(
                  child: Padding(
                    key: const Key('management-room-working'),
                    // A part is as high as a finger needs by itself.
                    padding: EdgeInsets.fromLTRB(
                      6,
                      widget.touch ? 0 : 2,
                      0,
                      widget.touch ? 0 : 2,
                    ),
                    child: compact
                        ? Row(
                            children: [
                              Expanded(
                                child: Row(
                                  children: [
                                    for (final (kind, words) in parts)
                                      if (kind == _Part.waiting ||
                                          (kind == _Part.working &&
                                              only != null) ||
                                          (kind == _Part.others &&
                                              parts.length == 1))
                                        Flexible(child: item(kind, words))
                                      else
                                        item(kind, words),
                                  ],
                                ),
                              ),
                              everything,
                            ],
                          )
                        : Row(
                            children: [
                              if (busy.isEmpty &&
                                  waits == 0 &&
                                  checking.isEmpty)
                                Icon(
                                  Icons.fact_check_outlined,
                                  size: 14,
                                  color: undecided
                                      ? ManagementColors.done
                                      : muted,
                                )
                              else
                                ManagementBusySign(waits: waits > 0),
                              Expanded(
                                child: LayoutBuilder(
                                  builder: (context, constraints) {
                                    final words = [
                                      for (final (kind, words) in parts) ...[
                                        part(
                                          kind,
                                          words,
                                          // Only what says what it is about is long.
                                          words.length > 1
                                              ? constraints.maxWidth * 0.55
                                              : constraints.maxWidth,
                                        ),
                                        if (kind != parts.last.$1)
                                          Text(
                                            '·',
                                            style: small?.copyWith(
                                              color: muted,
                                            ),
                                          ),
                                      ],
                                    ];
                                    return Wrap(
                                      crossAxisAlignment:
                                          WrapCrossAlignment.center,
                                      children: [
                                        ...words,
                                        const SizedBox(width: 2),
                                        everything,
                                      ],
                                    );
                                  },
                                ),
                              ),
                            ],
                          ),
                  ),
                ),
                if (!compact) ?board,
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _Section extends StatelessWidget {
  const _Section(this.label, [this.values = const {}]);
  final String label;
  final Map<String, Object?> values;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(6, 6, 6, 2),
    child: Semantics(
      header: true,
      child: ManagementText(
        label,
        values: values,
        style: Theme.of(context).textTheme.labelSmall
            ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant),
      ),
    ),
  );
}

/// One finished work. The whole line leads to its card.
class _ReportRow extends StatelessWidget {
  const _ReportRow({
    super.key,
    required this.report,
    required this.touch,
    required this.onTap,
    required this.asking,
    this.askLead,
    this.handNow,
  });
  final ValueChanged<ManagementAssignment>? askLead;
  final ValueChanged<ManagementAssignment>? handNow;
  final bool asking;
  final ManagementRoomReport report;
  final bool touch;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final item = report.item;
    return Tooltip(
      message: managementText(context, 'Show in Chat'),
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(6),
        child: ConstrainedBox(
          constraints: BoxConstraints(minHeight: touch ? 48 : 30),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 3),
            child: Row(
              children: [
                if (item.leadCheck == ManagementLeadCheck.checking)
                  const ManagementBusySign(waits: false)
                else
                  Icon(
                    Icons.fact_check_outlined,
                    size: 14,
                    color: item.waitsForUser
                        ? ManagementColors.done
                        : theme.colorScheme.onSurfaceVariant,
                  ),
                const SizedBox(width: 6),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        [
                          item.profileName,
                          item.title,
                        ].where((part) => part.isNotEmpty).join(' · '),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall,
                      ),
                      if (report.place.isNotEmpty)
                        Text(
                          report.place,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: muted,
                        ),
                      if (item.mergeUntil case final until?)
                        Text(managementMergeNote(context, until), style: muted),
                    ],
                  ),
                ),
                const SizedBox(width: 6),
                if (handNow case final handNow? when item.mergeUntil != null)
                  TextButton(
                    style: TextButton.styleFrom(
                      visualDensity: VisualDensity.compact,
                      padding: const EdgeInsets.symmetric(horizontal: 8),
                      minimumSize: Size(0, touch ? 40 : 26),
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      textStyle: theme.textTheme.labelMedium,
                    ),
                    onPressed: ManagementLinkScope.offlineOf(context)
                        ? null
                        : () => handNow(item),
                    child: const ManagementText('Handle Now', maxLines: 1),
                  ),
                if (askLead case final askLead?)
                  TextButton(
                    style: TextButton.styleFrom(
                      foregroundColor: ManagementColors.done,
                      visualDensity: VisualDensity.compact,
                      padding: const EdgeInsets.symmetric(horizontal: 8),
                      minimumSize: Size(0, touch ? 40 : 26),
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      textStyle: theme.textTheme.labelMedium,
                    ),
                    onPressed: asking ? null : () => askLead(item),
                    child: ManagementText(
                      asking ? 'Asking the Lead…' : 'Ask the Lead to Check',
                      maxLines: 1,
                    ),
                  ),
                Icon(
                  Icons.chevron_right,
                  size: touch ? 20 : 16,
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class ManagementBusySign extends StatelessWidget {
  const ManagementBusySign({super.key, required this.waits});
  final bool waits;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: 14,
    child: waits
        ? const Icon(
            Icons.notification_important_outlined,
            size: 14,
            color: ManagementColors.waiting,
          )
        : const ManagementBusySpinner(color: ManagementColors.working),
  );
}

/// Counts on by itself, so nothing around it is drawn again.
class ManagementElapsed extends StatefulWidget {
  const ManagementElapsed({super.key, required this.since, this.color});
  final DateTime since;
  final Color? color;

  @override
  State<ManagementElapsed> createState() => _ElapsedState();
}

class _ElapsedState extends State<ManagementElapsed> {
  late final Timer _clock;

  @override
  void initState() {
    super.initState();
    _clock = Timer.periodic(const Duration(seconds: 1), (_) => setState(() {}));
  }

  @override
  void dispose() {
    _clock.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final elapsed = DateTime.now().difference(widget.since);
    return Text(
      // The clock of a phone may be behind that of the desktop.
      elapsed.isNegative ? '' : managementDuration(elapsed),
      style: theme.textTheme.bodySmall?.copyWith(
        color: widget.color ?? theme.colorScheme.onSurfaceVariant,
        fontFeatures: const [FontFeature.tabularFigures()],
      ),
    );
  }
}

/// What a Bot is saying right now, below the newest message.
class ManagementRoomLiveEntry extends StatelessWidget {
  const ManagementRoomLiveEntry({
    super.key,
    required this.reply,
    this.touch = false,
  });
  final ManagementRoomLiveReply reply;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    return Container(
      // As high as the card of the answer it turns into.
      padding: ManagementEntryKind.padding(touch),
      decoration: ManagementEntryKind.progress.decoration(theme.colorScheme),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          ConstrainedBox(
            constraints: ManagementEntryKind.heading(touch),
            child: Row(
              children: [
                Icon(
                  Icons.smart_toy_outlined,
                  size: 14,
                  color: ManagementColors.progress,
                ),
                const SizedBox(width: 6),
                Flexible(
                  child: Text(
                    reply.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.labelLarge,
                  ),
                ),
                const SizedBox(width: 8),
                ManagementBusyMark(touch: touch),
              ],
            ),
          ),
          if (reply.text.trim().isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 2),
              child: ManagementMarkdown(source: reply.text, mouseOnly: touch),
            ),
          if (reply.tool case final tool? when tool.trim().isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 2),
              child: Text(
                tool.trim(),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall?.copyWith(color: muted),
              ),
            ),
        ],
      ),
    );
  }
}

/// Turns while an Agent works, and says for how long.
class ManagementBusyMark extends StatelessWidget {
  const ManagementBusyMark({
    super.key,
    this.waits = false,
    this.since,
    this.brief = false,
    this.touch = false,
  });
  final bool waits;
  final DateTime? since;

  /// Only the sign and the time, for a narrow line.
  final bool brief;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final color = waits ? ManagementColors.waiting : ManagementColors.working;
    final label = waits ? 'Waits for Your Answer' : 'Working';
    if (brief) {
      return Tooltip(
        message: managementText(context, label),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: 6,
          children: [
            ManagementBusySign(waits: waits),
            if (since case final since? when !waits)
              ManagementElapsed(since: since, color: color),
          ],
        ),
      );
    }
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          ManagementBusySign(waits: waits),
          const SizedBox(width: 6),
          Flexible(
            child: ManagementText(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: color),
            ),
          ),
          if (!waits && !touch) ...[
            const SizedBox(width: 6),
            ManagementBusyDots(color: color),
          ],
          if (since case final since? when !waits) ...[
            const SizedBox(width: 6),
            ManagementElapsed(since: since, color: color),
          ],
        ],
      ),
    );
  }
}

/// The messages that a worker has right now: the last one it was given before
/// it reports.
Set<String> managementRoomOpenMessages(List<ManagementRoomMessage> messages) =>
    {
      for (final message in messages)
        if (message.target case final target?
            when !target.bot &&
                message.delivery == ManagementRoomDelivery.delivered)
          target.id: message.id,
    }.values.toSet();
