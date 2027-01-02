import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_editor_context_card.dart';
import 'management_external_commands.dart';
import 'management_external_work_lines.dart';
import 'management_assignment_card.dart';
import 'management_attachments.dart';
import 'management_card_actions.dart';
import 'management_close_question.dart';
import 'management_colors.dart';
import 'management_file_links.dart';
import 'management_handoff_card.dart';
import 'management_link_scope.dart';
import 'management_localizations.dart';
import 'management_main_button.dart';
import 'management_markdown.dart';
import 'management_remote_hosts.dart';
import 'management_peer_orders.dart';
import 'management_remote_results_dialog.dart';
import 'management_remote_work_widgets.dart';
import 'management_review_buttons.dart';
import 'management_room_question.dart';
import 'management_room_question_status.dart';
import 'management_room_sent.dart';
import 'management_room_status_heading.dart';
import 'management_room_working.dart';
import 'management_selection.dart';
import 'management_transcript_line.dart';
import 'management_web_links.dart';
import 'management_work_heading.dart';

/// What a person can do with an entry. Anything left out is hidden.
typedef ManagementRoomEntryActions = ({
  VoidCallback? reply,

  /// Where the automatic turns are set.
  VoidCallback? checks,
  VoidCallback? undo,
  VoidCallback? takeBack,
  VoidCallback? sendNow,
  VoidCallback? cancel,
  VoidCallback? retry,

  /// For a task another computer did not take, to choose something else.
  VoidCallback? again,
  VoidCallback? openChat,
  VoidCallback? openWorker,
  bool offersWorker,
  VoidCallback? discard,
  VoidCallback? accept,
  VoidCallback? stop,

  /// When a report that waits for others reaches the lead at the latest, and
  /// what ends that wait.
  DateTime? mergeUntil,
  VoidCallback? handNow,

  /// The files of work on another computer, where work of this one has
  /// "View Changes" below the card.
  VoidCallback? changedFiles,

  /// Takes charge again of work someone on the other computer took over.
  VoidCallback? reclaim,

  /// For work another computer gave this one.
  VoidCallback? takeOver,
  VoidCallback? handBack,
  VoidCallback? askLead,

  /// Asks the other computer how the work stands.
  VoidCallback? check,
  VoidCallback? showProject,
  Future<bool> Function(List<List<int>> choices, List<String?> own)? answer,
  Future<bool> Function(bool approved)? resolveBotCreation,

  /// Types the words of the card into the Terminal of its Agent.
  Future<bool> Function()? sendToAgent,

  /// Opens the Terminal of the Agent that a card is about.
  VoidCallback? openAskedTerminal,

  /// Closes a question without an answer.
  Future<bool> Function(String text)? dismiss,
  VoidCallback? showQuoted,

  /// The same for one of several messages it answers, or for the one that
  /// answered its question.
  void Function(String id)? showAlso,

  /// From an acceptance to the report it is about.
  VoidCallback? showReport,

  /// The sentence that sends an external Agent to its work.
  Future<String> Function()? dispatchNow,

  /// The commands an external Agent ran for its work.
  ManagementCommandSource? commands,
});

String? _deliveryLabel(ManagementRoomDelivery? state) => switch (state) {
  null || ManagementRoomDelivery.answered => null,
  ManagementRoomDelivery.queued => 'Queued',
  ManagementRoomDelivery.sending => 'Sending…',
  ManagementRoomDelivery.answering => 'Working',
  ManagementRoomDelivery.delivered => 'Delivered',
  ManagementRoomDelivery.failed => 'Not Sent',
  ManagementRoomDelivery.interrupted => 'Not Finished',
  ManagementRoomDelivery.cancelled => 'Cancelled',
  ManagementRoomDelivery.uncertain ||
  ManagementRoomDelivery.unknown => 'State Unknown',
};

/// One message, or one thing that happened to a worker.
class ManagementRoomEntry extends StatelessWidget {
  const ManagementRoomEntry({
    super.key,
    required this.message,
    required this.actions,
    this.worker,
    this.sent,
    this.answers,
    this.choices,
    this.ownAnswers = false,
    this.answerWaits = false,
    this.onCancelAnswer,
    this.projectName,
    this.told,
    this.addedTo,
    this.lastReport = false,
    this.accepted,
    this.accepting = false,
    this.takingBack = false,
    this.notAccepted,
    this.marked = false,
    this.localFiles = false,
    this.changes,
    this.review,
    this.quoteOpen = false,
    this.onToggleQuote,
    this.toldTitle,
    this.onOpenHandedOver,
    this.current = false,
    this.touch = false,
    this.tools = const [],
    this.folded = false,
    this.onFold,
    this.compactCardAnswer = false,
    this.cardAnswer,
    this.answeredAt,
    this.typedAnswer = false,
    this.loaded = const [],
  });
  final ManagementRoomMessage message;
  final ManagementRoomEntryActions actions;
  final ManagementAssignment? worker;

  /// The work on another computer that was started from this message, while it
  /// is not certain that it arrived there.
  final ManagementAssignment? sent;

  /// The message this one replies to.
  final ManagementRoomMessage? answers;

  /// What is chosen so far when it is a question.
  final ManagementRoomChoices? choices;

  /// Whether the Host takes an answer in own words.
  final bool ownAnswers;

  /// Whether the answer to its question waits for the Host.
  final bool answerWaits;
  final VoidCallback? onCancelAnswer;

  /// Whether this is what [worker] reported last. Only this can be accepted,
  /// and only this tells whether it was.
  final bool lastReport;

  /// All that was said when it was accepted, if no other message shows it.
  final String? accepted;
  final bool accepting;
  final bool takingBack;

  /// Why the result could not be accepted.
  final String? notAccepted;

  /// The worker that has this message right now.
  final ManagementAssignment? told;

  /// The work on another computer that a further message was written for, with
  /// its files. Unlike [told], whether or not the message got there.
  final ManagementAssignment? addedTo;

  /// Whether the paths of its files belong to this computer.
  final bool localFiles;

  /// The files its work changed.
  final Widget? changes;

  /// Leads to the worktree it is about.
  final ManagementReviewButtons? review;

  /// Whether the quote of a card that has the title of its work shows.
  final bool quoteOpen;

  /// Null where that quote always shows.
  final VoidCallback? onToggleQuote;

  /// The work of the Agent the message was for.
  final String? toldTitle;

  /// Shows a conversation that was handed over.
  final ValueChanged<String>? onOpenHandedOver;

  /// Whether it is the newest message about [worker].
  final bool current;

  /// Whether it was just looked for.
  final bool marked;
  final bool touch;

  /// Buttons at the end of the heading.
  final List<Widget> tools;

  /// Whether only one line of a message to an Agent shows.
  final bool folded;
  final VoidCallback? onFold;

  /// The answer a question card sent, shown inside that card. The card has the
  /// words, so this is only its files and what became of it, without a frame.
  final bool compactCardAnswer;

  /// Whether that answer has words the user typed, which can be copied and
  /// replied to like any message.
  final bool typedAnswer;

  /// When the card of this question sent its answer.
  final DateTime? answeredAt;

  /// The card-generated answer message, rendered within its question card.
  final Widget? cardAnswer;

  /// The messages at hand, to tell which quoted answer a card sent.
  final Iterable<ManagementRoomMessage> loaded;

  /// Shown where several projects are mixed.
  final String? projectName;

  (String, String)? get _quote {
    final quote = message.quote;
    final (author, text) = quote == null
        ? (answers?.authorName, answers?.text)
        : (quote.author, quote.text);
    if (author == null || text == null) return null;
    return (author, managementSaidStart(text));
  }

  Widget _quoted(
    BuildContext context,
    Key key,
    String author,
    String text,
    VoidCallback? show,
  ) {
    final theme = Theme.of(context);
    return Padding(
      padding: EdgeInsets.only(left: _mine ? 0 : 20, top: 4, bottom: 2),
      child: Tooltip(
        message: show == null
            ? ''
            : managementText(context, 'Go to Original Message'),
        child: InkWell(
          key: key,
          onTap: show,
          child: Container(
            padding: const EdgeInsets.only(left: 8),
            decoration: BoxDecoration(
              border: Border(
                left: BorderSide(color: theme.colorScheme.outline, width: 2),
              ),
            ),
            child: Text(
              [
                author == 'You' ? managementText(context, author) : author,
                managementHostWords(context, text),
              ].where((part) => part.isNotEmpty).join(': '),
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// What became of the report. The message itself never changes.
  (String, ManagementAssignmentState)? get _happened => switch (message.event) {
    null => null,
    // Only work of an external Agent has a card before it starts.
    ManagementAssignmentState.preparing when worker?.external != null => (
      worker?.state == ManagementAssignmentState.preparing
          ? 'Waiting To Be Claimed'
          : 'Work Given',
      ManagementAssignmentState.preparing,
    ),
    ManagementAssignmentState.running => (
      'Started Working',
      ManagementAssignmentState.running,
    ),
    ManagementAssignmentState.reported => switch (lastReport
        ? worker?.state
        : null) {
      ManagementAssignmentState.reported => (
        managementWorkLabel(worker!),
        // Nothing the user has to do, so it does not stand out.
        worker!.waitsForUser
            ? ManagementAssignmentState.reported
            : ManagementAssignmentState.running,
      ),
      ManagementAssignmentState.accepted => (
        managementWorkLabel(worker!),
        ManagementAssignmentState.accepted,
      ),
      _ => ('Reported', ManagementAssignmentState.running),
    },
    ManagementAssignmentState.accepted
        when worker?.state == ManagementAssignmentState.accepted =>
      (managementWorkLabel(worker!), ManagementAssignmentState.accepted),
    final event => (managementAssignmentLook(event).$1, event),
  };

  bool get _mine => message.author == ManagementRoomAuthor.user;

  /// It is about a project of another computer.
  bool get _remote => managementIsRemoteProject(message.projectId);

  /// The other computer is being asked about this work, which the card says.
  bool get _asking => worker?.remote?.checking ?? false;

  /// It was written for work that already runs on another computer.
  bool get _further => switch (message.target) {
    final target? => _remote && !target.bot && target.id != message.id,
    null => false,
  };

  /// Nobody is asked while the computers are not connected.
  bool get _isAsked => switch (sent?.remote) {
    final remote? =>
      remote.checking || remote.canCheck || remote.contact == null,
    null => false,
  };

  /// The other computer it has to do with, if there is one.
  Widget? get _host => switch ((worker?.remote, message.from ?? worker?.from)) {
    (final remote?, _) => ManagementHostLabel(remote.hostName),
    (_, final from?) => ManagementHostLabel(from, from: true),
    _ => null,
  };

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) => _entry(context, constraints.maxWidth),
  );

  // Nothing in the card may build from its own constraints: a card of the user
  // is as wide as its words, which only intrinsic sizes can tell.
  /// Not handed to the Host yet, so it can still be changed here.
  bool get _waits => message.outbound.state == 'waiting';

  Widget _entry(BuildContext context, double width) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final event = message.event;
    final kind = ManagementEntryKind.of(message);
    // First among the buttons, and drawn apart from them.
    final open = actions.offersWorker && onFold == null
        ? actions.openWorker
        : null;
    final buttons = [
      ('View Report', actions.showReport),
      ('Open Chat', actions.openChat),
      ('Automatic Checks', actions.checks),
      ('Check Again', actions.check),
      ('Stop', actions.stop),
      ('Undo', actions.undo),
      ('Take Back', actions.takeBack),
      (takingBack ? 'Taking Back…' : 'Take Back', actions.reclaim),
      ('Take Over', actions.takeOver),
      ('Hand Back', actions.handBack),
      ('Ask the Lead to Join', actions.askLead),
      ('Send Now', actions.sendNow),
      ('Cancel', actions.cancel),
      ('Retry', actions.retry),
      (_waits ? 'Edit' : 'Change and Send Again', actions.again),
      ('Discard', actions.discard),
    ].where((button) => button.$2 != null);
    // The label turns into a sign of life while someone works on it.
    final answering = message.delivery == ManagementRoomDelivery.answering;
    final activity = told?.activity;
    final busy =
        answering && message.problem == null ||
            activity == ManagementWorkerActivity.working ||
            activity == ManagementWorkerActivity.waiting
        ? ManagementBusyMark(
            waits: activity == ManagementWorkerActivity.waiting,
            since: told?.activeSince,
            touch: touch,
          )
        : null;
    final delivery = busy != null
        ? null
        : told?.reportsActivity == false
        ? 'Delivered, This Agent Reports No Progress'
        : message.held
        ? 'Sending…'
        : sent != null && !_isAsked
        ? 'State Unknown'
        : switch (message.outbound.state) {
            'waiting' => 'Waiting for Connection',
            'unconfirmed' => 'Checking Once the Connection Is Back',
            'notAllowed' => 'Not Sent, No Permission',
            'arrivalUnknown' => 'It Is Not Known Whether It Arrived',
            'askingPeer' => 'Asking the Other Computer…',
            _ => _deliveryLabel(message.delivery),
          };
    final takenBack = _takenBackLabel(message.takenBack);
    // Several Bots get along at their own pace, unless nothing differs yet.
    final apart =
        !message.held &&
        (answering ||
            message.targets.any(
              (each) =>
                  each.delivery != message.delivery ||
                  each.takenBack != message.takenBack ||
                  each.problem != null,
            )) &&
        message.targets.isNotEmpty;
    final local = MaterialLocalizations.of(context);
    final when = switch (message.createdAt) {
      final at? => managementMessageTime(context, at),
      null => '',
    };
    // On a phone the state of a worker needs the room beside its name.
    final narrow = event != null && worker != null && width < _narrowBelow;
    final below =
        narrow ||
        touch &&
            (event != null && worker != null ||
                kind == ManagementEntryKind.progress);
    final title = event == null ? '' : message.workTitle ?? worker?.title ?? '';
    // The quote repeats what the title already says, so it waits to be asked
    // for.
    final hides =
        worker != null &&
        title.isNotEmpty &&
        !compactCardAnswer &&
        onToggleQuote != null &&
        (_quote != null || message.alsoAnswers.isNotEmpty);
    final quotes = !compactCardAnswer && (!hides || quoteOpen);
    final height = ManagementCardActions.heightFor(touch);
    // Without room for words the buttons of the worktree are icons.
    final compact = width < _narrowBelow;
    final progress = kind == ManagementEntryKind.progress
        ? Flexible(
            flex: 3,
            child: ManagementText(
              'Progress, Not the Result',
              maxLines: touch ? 2 : 1,
              overflow: TextOverflow.ellipsis,
              style: muted?.copyWith(color: ManagementColors.progress),
            ),
          )
        : null;
    final project = projectName == null
        ? null
        : Flexible(
            flex: 2,
            child: InkWell(
              onTap: actions.showProject,
              borderRadius: BorderRadius.circular(4),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4),
                child: Text(
                  '# $projectName',
                  maxLines: touch && _remote ? 2 : 1,
                  overflow: TextOverflow.ellipsis,
                  style: muted,
                ),
              ),
            ),
          );
    final heading = [
      if (_mine) ...[
        Flexible(
          child: Padding(
            padding: const EdgeInsets.only(right: 4),
            child: ManagementText(
              'You',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.labelLarge?.copyWith(
                color: ManagementColors.mine,
              ),
            ),
          ),
        ),
      ] else ...[
        Icon(
          message.author == ManagementRoomAuthor.bot
              ? Icons.smart_toy_outlined
              : kind == ManagementEntryKind.progress
              ? Icons.more_horiz
              : event == null
              ? Icons.terminal
              : managementAssignmentLook(event).$2,
          size: 14,
          color: event == null
              ? kind.tint(colors) ?? colors.onSurfaceVariant
              : managementAssignmentTint(colors, _happened!.$2),
        ),
        const SizedBox(width: 6),
        Flexible(
          flex: 2,
          child: _toWorker(
            context,
            message.author == ManagementRoomAuthor.worker,
            Text(
              message.authorName,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.labelLarge,
            ),
          ),
        ),
        const SizedBox(width: 8),
      ],
      if (!below)
        if (_host case final host?) Flexible(flex: 2, child: host),
      if (progress != null && !touch) progress,
      if (event != null)
        // What happened says more than a long name or project.
        Flexible(
          flex: 3,
          child: ManagementText(
            _happened!.$1,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: muted?.copyWith(
              color: managementAssignmentTint(colors, _happened!.$2),
            ),
          ),
        ),
      if (!below) ?project,
    ];
    // Everything about a message stands on its own ground, and in the same
    // order for everyone: who and when, the words, then what became of it.
    final card = kind.decoration(colors, marked: marked);
    // The most the card can give its rows.
    final rowWidth =
        width * (_mine ? _mineShare : 1) -
        (card == null ? 0 : ManagementEntryKind.padding(touch).horizontal);
    final openAgent = onFold == null || actions.openWorker == null
        ? null
        : (bool labelled) => ManagementOpenAgentButton(
            touch: touch,
            line: true,
            labelled: labelled,
            onPressed: actions.openWorker,
          );
    final offline = ManagementLinkScope.offlineOf(context);
    final copies =
        compactCardAnswer &&
        (typedAnswer ||
            message.files.isNotEmpty ||
            message.editorContext != null ||
            message.peerFiles != null);
    // On a phone, what became of an own message stands beside its name.
    final inline = touch && _mine && !folded && !compactCardAnswer;
    final became = [
      if (_mine && !apart) ?busy,
      if (delivery case final delivery? when _mine && !apart)
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 4),
          child: ManagementText(delivery, style: muted),
        ),
      if (takenBack case final takenBack? when !apart)
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 4),
          child: ManagementText(
            takenBack,
            style: muted?.copyWith(
              color: message.takenBack == ManagementRoomTakeBack.failed
                  ? colors.error
                  : ManagementColors.waiting,
            ),
          ),
        ),
    ];
    final reviews = folded || compactCardAnswer
        ? null
        : review?.buttons(context, height: height, labelled: !compact);
    final agentCard =
        !compactCardAnswer &&
        (reviews != null || !_mine && (worker != null || open != null));
    final controls = [
      for (final (label, action) in buttons)
        TextButton(
          style: TextButton.styleFrom(
            // Quiet, but seen to be a button.
            foregroundColor: agentCard && action == actions.stop
                ? colors.onSurfaceVariant
                : null,
            side: agentCard && action == actions.stop
                ? BorderSide(color: colors.outlineVariant)
                : null,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(8),
            ),
            visualDensity: touch
                ? VisualDensity.standard
                : VisualDensity.compact,
            padding: const EdgeInsets.symmetric(horizontal: 8),
            minimumSize: touch
                ? Size(44, inline ? 40 : 44)
                : Size(0, narrow ? height : 26),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            textStyle: theme.textTheme.labelMedium,
          ),
          onPressed:
              // Only what stays on this computer works offline.
              offline &&
                      !_waits &&
                      action != actions.openChat &&
                      action != actions.discard ||
                  label == 'Taking Back…' ||
                  _asking && action == actions.reclaim
              ? null
              : action,
          child: ManagementText(
            label,
            values: {'name': worker?.remote?.hostName ?? ''},
          ),
        ),
    ];
    final time = ConstrainedBox(
      // Gives way in a very narrow card, unlike the buttons.
      constraints: const BoxConstraints(maxWidth: 150),
      child: Text(
        when,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: muted,
      ),
    );
    final entry = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (compactCardAnswer)
          const SizedBox.shrink()
        else if (folded)
          ManagementRoomSentLine(
            message: message,
            when: when,
            touch: touch,
            state: delivery,
            busy: busy,
            openAgent: openAgent,
            title: toldTitle,
            width: rowWidth,
            onOpen: onFold!,
          )
        else if (inline)
          ManagementRoomStatusHeading(
            who: [...heading, time],
            became: [
              for (final each in became)
                Padding(padding: const EdgeInsets.only(right: 4), child: each),
              ...controls,
            ],
            tools: tools,
          )
        else
          ConstrainedBox(
            constraints: ManagementEntryKind.heading(touch),
            child: Row(
              children: [
                Expanded(child: Row(children: heading)),
                const SizedBox(width: 8),
                time,
                const SizedBox(width: 4),
                ...tools,
                ?openAgent?.call(
                  rowWidth >= ManagementRoomSentLine.labelledFrom,
                ),
                if (onFold case final fold?)
                  managementFoldButton(
                    context,
                    open: true,
                    touch: touch,
                    tap: fold,
                  ),
              ],
            ),
          ),
        if (!folded) ...[
          // Where the card has its title first, the quote follows it.
          if (narrow)
            ManagementWorkHeading(
              messageId: message.id,
              title: title,
              branch: worker!.workspaceName,
              project: projectName,
              onProject: actions.showProject,
              host: _host,
              width: rowWidth,
              touch: touch,
              expanded: hides ? quoteOpen : null,
              onTap: hides ? onToggleQuote : actions.openWorker,
              openOn: worker!.remote?.hostName,
            ),
          if (quotes)
            for (final each in message.alsoAnswers)
              _quoted(
                context,
                ValueKey('management-quote-${message.id}-${each.id}'),
                each.author,
                managementCardChoiceWords(
                      context,
                      loaded,
                      each.id,
                      each.text,
                    ) ??
                    managementSaidStart(each.text),
                switch (actions.showAlso) {
                  final show? => () => show(each.id),
                  null => null,
                },
              ),
          if (quotes)
            if (_quote case (final author, final text)?)
              _quoted(
                context,
                ValueKey('management-quote-${message.id}'),
                author,
                managementCardChoiceWords(
                      context,
                      loaded,
                      message.replyTo,
                      text,
                    ) ??
                    text,
                actions.showQuoted,
              ),
          if (progress != null && touch)
            Padding(
              padding: const EdgeInsets.only(left: 20),
              child: Row(
                children: [
                  if (_host case final host?) Flexible(flex: 2, child: host),
                  progress,
                  ?project,
                ],
              ),
            ),
          if (event != null && worker != null && !narrow)
            Padding(
              padding: const EdgeInsets.only(left: 20),
              child: Row(
                children: [
                  if (below)
                    if (_host case final host?) Flexible(flex: 2, child: host),
                  Flexible(
                    flex: 3,
                    child: _titleLine(context, title, hides, muted),
                  ),
                  if (below) ?project,
                ],
              ),
            ),
          // The words of the question are in its card.
          if (message.question case final asked?)
            ManagementRoomQuestionCard(
              asked: asked,
              choices: choices ?? ManagementRoomChoices(asked.items.length),
              ownAnswers: ownAnswers,
              waiting: answerWaits,
              onCancelWaiting: onCancelAnswer,
              onAnswer: actions.answer,
              onResolveBotCreation: actions.resolveBotCreation,
              onSendToAgent: actions.sendToAgent,
              onOpenTerminal: actions.openAskedTerminal,
              onDismiss: actions.dismiss,
              onShowAnswer: actions.showAlso,
              cardAnswer: cardAnswer,
              answeredAt: answeredAt,
              touch: touch,
            )
          else if (message.handoff case final handoff?)
            ManagementHandoffCard(
              handoff: handoff,
              onOpen: onOpenHandedOver,
              touch: touch,
            )
          // The start only repeats the title above.
          else if (!compactCardAnswer &&
              message.text.isNotEmpty &&
              !((event == ManagementAssignmentState.running ||
                      worker?.external != null &&
                          event == ManagementAssignmentState.preparing) &&
                  worker != null))
            _mine ? _own(context) : _words(context),
          if (message.editorContext case final attached?)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: ManagementEditorContextCard(attached),
            ),
          if (message.files case final files when files.isNotEmpty)
            Padding(
              padding: EdgeInsets.only(left: _mine ? 0 : 20, top: 4),
              child: ManagementAttachmentChips(
                items: files,
                localFiles: localFiles,
              ),
            ),
          if (message.peerFiles case final peerFiles?)
            Padding(
              padding: EdgeInsets.only(left: _mine ? 0 : 20, top: 4),
              child: ManagementPeerIncomingFiles(peerFiles),
            ),
          if (changes case final changes?)
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 6),
              child: changes,
            ),
          if (current && ManagementRemoteState.of(worker))
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 4),
              child: ManagementRemoteState(worker!),
            ),
          if (current && worker != null)
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 4),
              child: ManagementPeerOwnerLine(worker!),
            ),
          if (current && worker?.external != null)
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 4),
              child: ManagementExternalWorkLines(worker!),
            ),
          if (actions.commands case final commands?)
            Padding(
              padding: const EdgeInsets.only(left: 20),
              child: ManagementExternalCommands(commands),
            ),
          // Its files on their way, on the message they were added to.
          if (_further)
            if (addedTo ?? told case final work?
                when ManagementRemoteState.ofMessage(work, message.id))
              Padding(
                padding: const EdgeInsets.only(left: 20, top: 4),
                child: ManagementRemoteState(work, messageId: message.id),
              ),
          if (message.whileAway)
            if (message.remoteAt?.toLocal() case final at?)
              Padding(
                padding: const EdgeInsets.only(left: 20, top: 4),
                child: ManagementText(
                  'Happened at {time}, while this computer was not connected.',
                  values: {
                    'time': [
                      local.formatShortMonthDay(at),
                      local.formatTimeOfDay(
                        TimeOfDay.fromDateTime(at),
                        alwaysUse24HourFormat:
                            MediaQuery.alwaysUse24HourFormatOf(context),
                      ),
                    ].join(' '),
                  },
                  style: muted,
                ),
              ),
          if (lastReport && ManagementWorkEvidence.of(worker))
            ManagementWorkEvidence(worker!, words: accepted),
          // What a Bot tells a worker is on its way like a message of the user.
          if (message.target case final target? when !_mine)
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 2),
              child: _toWorker(
                context,
                !target.bot,
                Text(
                  [
                    managementText(context, 'To: {name}', {
                      'name': target.name,
                    }),
                    if (delivery != null) managementText(context, delivery),
                  ].join(' · '),
                  style: muted?.copyWith(
                    color:
                        managementDeliveryTint(colors, message.delivery) ??
                        (target.bot || actions.openWorker == null
                            ? null
                            : ManagementColors.link),
                  ),
                ),
              ),
            ),
          if (busy != null && !_mine)
            Padding(padding: const EdgeInsets.only(left: 20), child: busy),
        ],
        if (apart)
          for (final each in message.targets)
            _eachBot(context, each, muted, colors),
        // Says the same as the problem, and what can be done about it.
        if (sent case final sent? when ManagementRemoteState.of(sent))
          Padding(
            padding: EdgeInsets.only(left: _mine ? 0 : 20, top: 2),
            child: ManagementRemoteState(sent),
          )
        else if (message.problem case final problem?
            when !apart &&
                !ManagementRemoteState.says(addedTo, message.id, problem))
          Padding(
            padding: EdgeInsets.only(left: _mine ? 0 : 20, top: 2),
            child: ManagementText(problem, style: muted),
          ),
        if (copies ||
            !inline && became.isNotEmpty ||
            actions.accept != null ||
            actions.handNow != null ||
            open != null ||
            actions.changedFiles != null ||
            actions.dispatchNow != null ||
            !inline && buttons.isNotEmpty ||
            reviews != null)
          Padding(
            padding: agentCard
                ? const EdgeInsets.only(left: 20, top: 6)
                : EdgeInsets.zero,
            child: _buttonRow(
              context,
              agentCard: agentCard,
              primary: [
                if (actions.accept case final accept?
                    when worker?.remote != null)
                  ManagementMainButton(
                    label: accepting ? 'Accepting…' : 'Accept Work',
                    icon: Icons.check,
                    color: ManagementColors.done,
                    touch: touch,
                    onPressed: offline || accepting || _asking ? null : accept,
                  )
                else if (actions.accept case final accept?)
                  (worker?.leadCheck == null
                      ? ManagementMainButton.accept
                      : ManagementMainButton.askLead)(
                    onPressed: offline || accepting ? null : accept,
                    touch: touch,
                    busy: accepting,
                  ),
                if (actions.handNow case final now?)
                  TextButton(
                    key: ValueKey(
                      'management-hand-now-${message.assignmentId}',
                    ),
                    onPressed: offline ? null : now,
                    child: const ManagementText('Handle Now'),
                  ),
                if (actions.dispatchNow case final command?)
                  ManagementDispatchNowButton(command: command, touch: touch),
              ],
              open: open == null
                  ? null
                  : ManagementOpenAgentButton(
                      touch: touch,
                      height: height,
                      label: _remote
                          ? 'Open On {name}'
                          : message.terminal == null
                          ? 'Open Agent'
                          : 'Open Terminal',
                      values: {'name': worker?.remote?.hostName ?? ''},
                      onPressed: open,
                    ),
              review: [
                ...?reviews,
                if (actions.changedFiles case final show?)
                  ManagementRemoteResultsButton(
                    key: ValueKey(
                      'management-remote-results-${message.assignmentId}',
                    ),
                    touch: touch,
                    onPressed: show,
                  ),
              ],
              others: [
                if (!inline) ...became,
                if (!inline) ...controls,
                if (copies) ...tools,
              ],
            ),
          ),
        if (actions.mergeUntil case final until?)
          Padding(
            padding: const EdgeInsets.only(left: 20, top: 4),
            child: Text(managementMergeNote(context, until), style: muted),
          ),
        if (notAccepted case final problem?)
          Padding(
            padding: const EdgeInsets.only(left: 20, top: 4),
            child: ManagementNotAccepted(problem),
          ),
      ],
    );
    // The first child only stands for the heading.
    if (compactCardAnswer && entry.children.length == 1) {
      return const SizedBox.shrink();
    }
    if (compactCardAnswer) {
      return Padding(padding: const EdgeInsets.only(top: 8), child: entry);
    }
    final ground = AnimatedContainer(
      duration: const Duration(milliseconds: 200),
      padding: card == null
          ? EdgeInsets.zero
          : ManagementEntryKind.padding(touch),
      decoration:
          card ??
          BoxDecoration(
            color: marked
                ? colors.secondaryContainer
                : colors.secondaryContainer.withValues(alpha: 0),
            borderRadius: BorderRadius.circular(8),
          ),
      child: entry,
    );
    if (!_mine) return ground;
    // As wide as its words, at the side of the user.
    return Align(
      alignment: Alignment.centerRight,
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: width * _mineShare),
        child: IntrinsicWidth(child: ground),
      ),
    );
  }

  /// The buttons of a card of an Agent share one row and height. Others keep
  /// their own sizes.
  Widget _buttonRow(
    BuildContext context, {
    required bool agentCard,
    required List<Widget> primary,
    required Widget? open,
    required List<Widget> review,
    required List<Widget> others,
  }) => agentCard
      ? ManagementCardActions(
          touch: touch,
          primary: primary,
          open: open,
          review: review,
          others: others,
        )
      : Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: 4,
          children: [...primary, ?open, ...review, ...others],
        );

  static const _mineShare = 0.85;

  /// Narrower than this, a card of work has its title on a line of its own.
  static const _narrowBelow = 480.0;

  /// The work of a wide card. Its name already leads to the Terminal, so the
  /// title shows the quote where that one is hidden.
  Widget _titleLine(
    BuildContext context,
    String title,
    bool hides,
    TextStyle? muted,
  ) {
    final words = Text(
      [
        title,
        if (worker!.workspaceName.isNotEmpty) worker!.workspaceName,
      ].join(' · '),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: muted?.copyWith(
        color: hides || actions.openWorker != null
            ? ManagementColors.link
            : null,
      ),
    );
    if (!hides) return _toWorker(context, true, words);
    return Align(
      alignment: AlignmentDirectional.centerStart,
      widthFactor: 1,
      heightFactor: 1,
      child: Tooltip(
        message: managementText(
          context,
          quoteOpen ? 'Hide Message' : 'Show Message',
        ),
        child: InkWell(
          key: ValueKey('management-work-title-${message.id}'),
          onTap: onToggleQuote,
          borderRadius: BorderRadius.circular(4),
          child: words,
        ),
      ),
    );
  }

  static String? _takenBackLabel(ManagementRoomTakeBack? state) =>
      switch (state) {
        null => null,
        ManagementRoomTakeBack.requested => 'Taking Back…',
        ManagementRoomTakeBack.delivered => 'Asked to Ignore This',
        ManagementRoomTakeBack.failed => 'Not Taken Back',
      };

  /// How far the message came at one of the Bots it was for.
  Widget _eachBot(
    BuildContext context,
    ManagementRoomSent sent,
    TextStyle? muted,
    ColorScheme colors,
  ) {
    final works =
        sent.delivery == ManagementRoomDelivery.answering &&
        sent.problem == null;
    final state =
        _takenBackLabel(sent.takenBack) ??
        switch (sent.delivery) {
          ManagementRoomDelivery.answering when works => null,
          ManagementRoomDelivery.answered => 'Answered',
          final delivery => _deliveryLabel(delivery),
        };
    return Padding(
      key: ValueKey('management-sent-to-${message.id}-${sent.target.id}'),
      padding: const EdgeInsets.only(top: 4),
      child: Wrap(
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: 8,
        children: [
          Text(sent.target.name, style: muted),
          if (state != null)
            ManagementText(
              state,
              style: muted?.copyWith(
                color: sent.takenBack != null
                    ? ManagementColors.waiting
                    : managementDeliveryTint(colors, sent.delivery),
              ),
            )
          else if (works)
            ManagementBusyMark(waits: false, touch: touch),
          if (sent.problem case final problem?)
            ManagementText(problem, style: muted),
        ],
      ),
    );
  }

  /// Leads to the Terminal of the worker that [child] names.
  Widget _toWorker(BuildContext context, bool names, Widget child) {
    final open = names ? actions.openWorker : null;
    if (open == null) return child;
    return Align(
      alignment: AlignmentDirectional.centerStart,
      widthFactor: 1,
      heightFactor: 1,
      child: Tooltip(
        message: switch (worker?.remote) {
          final remote? => managementText(context, 'Open On {name}', {
            'name': remote.hostName,
          }),
          null => managementText(context, 'Open Agent'),
        },
        child: InkWell(
          onTap: open,
          borderRadius: BorderRadius.circular(4),
          child: child,
        ),
      ),
    );
  }

  Widget _own(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 2),
    child: ManagementSelection(
      mouseOnly: touch,
      child: ManagementLinkedWords(
        before: [
          for (final sent in message.sent)
            TextSpan(
              text: '@${sent.target.name} ',
              style: const TextStyle(color: ManagementColors.link),
            ),
        ],
        text: managementAsksToClose(_quote?.$2 ?? '')
            ? managementText(context, message.text)
            : managementOwnAnswerWords(context, message.text),
        links: message.fileLinks,
        style: managementBody(context),
      ),
    ),
  );

  Widget _words(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      _markdown(context),
      if (message.text.contains('alera-edit:'))
        ManagementEditReviewButton(message.text),
    ],
  );

  Widget _markdown(BuildContext context) => Padding(
    padding: const EdgeInsets.only(left: 20, top: 2),
    child: ManagementWebLinks.unlinked(
      message.externalAgent,
      ManagementMarkdown(
        source: switch (message.wakes) {
          (:final used, :final limit) => managementText(
            context,
            used < limit
                ? '{name} has used {used} of {limit} automatic turns for today. When they are used up, reports of its Agents wait until tomorrow or until you raise the limit in the settings of the group chat.'
                : '{name} has used all {limit} automatic turns for today. New reports of its Agents wait until tomorrow or until you raise the limit in the settings of the group chat.',
            {'name': message.authorName, 'used': used, 'limit': limit},
          ),
          null => managementHostWords(context, message.text),
        },
        citations: message.citations,
        files: message.fileLinks,
        mouseOnly: touch,
      ),
    ),
  );
}
