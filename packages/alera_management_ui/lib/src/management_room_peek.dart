import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';

import 'management_diagrams.dart';
import 'management_file_access.dart';
import 'management_link_scope.dart';
import 'management_localizations.dart';
import 'management_message_links.dart';
import 'management_room_changes_card.dart';
import 'management_room_entry.dart';
import 'management_rooms_controller.dart';
import 'management_web_links.dart';

/// Shows one message of the group chat above whatever is on screen, which
/// keeps its place. What waits for the user can be answered and accepted here.
Future<void> showManagementRoomPeek(
  BuildContext context, {
  required ManagementRoomsController rooms,
  required ManagementSessionMemory memory,
  required String messageId,
  required bool canControl,
  required bool canDecide,
  required bool touch,
  required bool localFiles,

  /// Leads to the message itself.
  required ValueChanged<String> onJump,

  /// Starts an answer. Null for a message nobody can answer here.
  VoidCallback? Function(ManagementRoomMessage message)? reply,
  ValueChanged<ManagementAssignment>? openWorker,
}) {
  final locale = managementLocale(context);
  final files = ManagementFileScope.of(context, listen: false);
  final withWebLinks = ManagementWebLinks.carriedFrom(context);
  final withDiagrams = ManagementDiagrams.carriedFrom(context);
  final size = MediaQuery.sizeOf(context);
  return showDialog<void>(
    context: context,
    builder: (context) => ManagementLocaleScope(
      locale: locale,
      child: Dialog(
        insetPadding: EdgeInsets.all(size.width < 600 ? 12 : 32),
        clipBehavior: Clip.antiAlias,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: 680,
            maxHeight: size.height * 0.8,
          ),
          child: _withFiles(
            context,
            files,
            withDiagrams(
              withWebLinks(
                ManagementRoomPeek(
                  rooms: rooms,
                  memory: memory,
                  messageId: messageId,
                  canControl: canControl,
                  canDecide: canDecide,
                  touch: touch,
                  localFiles: localFiles,
                  openWorker: openWorker,
                  onJump: onJump,
                  reply: reply,
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

/// A file in a tab lies below the dialog, which is in the way then.
Widget _withFiles(
  BuildContext context,
  ManagementFileAccess? files,
  Widget child,
) => files == null
    ? child
    : ManagementFileScope(
        access: files,
        onShown: () => Navigator.of(context).pop(),
        child: child,
      );

class ManagementRoomPeek extends StatefulWidget {
  const ManagementRoomPeek({
    super.key,
    required this.rooms,
    required this.memory,
    required this.messageId,
    required this.canControl,
    required this.canDecide,
    required this.touch,
    required this.localFiles,
    required this.onJump,
    this.reply,
    this.openWorker,
  });
  final ManagementRoomsController rooms;
  final ManagementSessionMemory memory;
  final String messageId;

  /// Whether the user may write at all. Whether the Host can be reached is
  /// followed while this is open.
  final bool canControl;
  final bool canDecide;
  final bool touch;
  final bool localFiles;
  final ValueChanged<String> onJump;
  final VoidCallback? Function(ManagementRoomMessage message)? reply;
  final ValueChanged<ManagementAssignment>? openWorker;

  @override
  State<ManagementRoomPeek> createState() => _ManagementRoomPeekState();
}

class _ManagementRoomPeekState extends State<ManagementRoomPeek> {
  /// The messages opened one from another. The last one shows.
  late final _trail = [widget.messageId];
  final _diffs = ManagementRoomDiffs();

  /// What was read of a message that the chat below does not have.
  ManagementRoomMessage? _read;
  bool _gone = false;
  bool _failed = false;
  String? _problem;
  bool _reading = false;
  bool _again = false;

  ManagementRoomsController get _rooms => widget.rooms;
  String get _id => _trail.last;

  /// The chat below follows every change, so what it has comes first.
  ManagementRoomMessage? get _message => _rooms.message(_id) ?? _read;

  @override
  void initState() {
    super.initState();
    _rooms.addListener(_changed);
    unawaited(_load());
  }

  @override
  void dispose() {
    _rooms.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (!mounted) return;
    // The panel below tells of the link while it is built, and this dialog is
    // on another route, which cannot be marked then.
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _changed());
      return;
    }
    setState(() {});
    if (_rooms.message(_id) == null) unawaited(_load());
  }

  /// Whoever asks meanwhile gets one more look.
  Future<void> _load() async {
    if (_reading) {
      _again = true;
      return;
    }
    _reading = true;
    do {
      _again = false;
      final id = _id;
      ManagementRoomMessage? found;
      var failed = false;
      try {
        found = await _rooms.look(id);
      } catch (_) {
        failed = true;
      }
      if (!mounted) return;
      if (id != _id) {
        _again = true;
        continue;
      }
      setState(() {
        _failed = failed;
        // What was read before still helps when the connection is gone.
        if (!failed) {
          _read = found;
          _gone = found == null;
        }
      });
    } while (_again);
    _reading = false;
  }

  void _show(void Function() step) {
    setState(() {
      step();
      _read = null;
      _gone = _failed = false;
      _problem = null;
    });
    unawaited(_load());
  }

  Future<bool> _answer(
    ManagementRoomMessage message,
    List<List<int>> choices,
    List<String?> own,
  ) async {
    setState(() => _problem = null);
    final sent = await _rooms.answer(message, choices, own);
    if (sent) widget.memory.forgetRoomChoices(message.id);
    if (!mounted) return sent;
    if (!sent) setState(() => _problem = _rooms.error);
    await _load();
    return sent;
  }

  Future<bool> _dismiss(ManagementRoomMessage message, String text) async {
    setState(() => _problem = null);
    final closed = await _rooms.dismiss(message, text);
    if (!mounted) return closed;
    if (!closed) setState(() => _problem = _rooms.error);
    await _load();
    return closed;
  }

  Future<void> _accept(ManagementAssignment item) async {
    await _rooms.finish(item);
    if (mounted) await _load();
  }

  void _leave(VoidCallback next) {
    Navigator.of(context).pop();
    next();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final message = _message;
    final worker = _rooms.worker(message?.assignmentId);
    final report =
        message != null &&
        worker != null &&
        message.event == ManagementAssignmentState.reported &&
        _rooms.reportOf(worker) == message.id;
    final reply = message == null ? null : widget.reply?.call(message);
    // A dialog is another route, which the scope of the chat does not reach.
    final state = managementCitationState(
      message == null
          ? null
          : message.question?.waits ?? false
          ? ManagementRoomCitationState.asks
          : report &&
                worker.remote == null &&
                worker.state == ManagementAssignmentState.reported
          ? worker.waitsForUser
                ? ManagementRoomCitationState.reported
                : ManagementRoomCitationState.checking
          : null,
    );
    final content = Column(
      key: const Key('management-room-peek'),
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 8, 8, 4),
          child: Row(
            children: [
              if (_trail.length > 1)
                IconButton(
                  onPressed: () => _show(_trail.removeLast),
                  tooltip: managementText(
                    context,
                    'Back to the Previous Message',
                  ),
                  icon: const Icon(Icons.arrow_back, size: 18),
                ),
              Expanded(
                child: Wrap(
                  spacing: 8,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    ManagementText(
                      'Referenced Message',
                      style: theme.textTheme.titleSmall,
                    ),
                    if (state case (final label, final tint)?)
                      ManagementText(
                        label,
                        style: theme.textTheme.labelMedium?.copyWith(
                          color: tint,
                        ),
                      ),
                  ],
                ),
              ),
              IconButton(
                onPressed: () => Navigator.of(context).pop(),
                tooltip: managementText(context, 'Close'),
                icon: const Icon(Icons.close, size: 18),
              ),
            ],
          ),
        ),
        Flexible(
          child: SingleChildScrollView(
            key: ValueKey('management-peek-$_id'),
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
            child: message == null
                ? _note(context)
                : ManagementMessageLinks(
                    onOpen: (id) => _show(() => _trail.add(id)),
                    child: _entry(message, worker, report: report),
                  ),
          ),
        ),
        if (_problem case final problem?)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 4),
            child: ManagementText(
              problem,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ),
        if (message != null || _failed)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
            child: Wrap(
              alignment: WrapAlignment.end,
              spacing: 8,
              runSpacing: 4,
              children: [
                if (reply case final reply?)
                  TextButton.icon(
                    key: const Key('management-peek-reply'),
                    onPressed: () => _leave(reply),
                    icon: const Icon(Icons.reply, size: 16),
                    label: const ManagementText('Reply'),
                  ),
                OutlinedButton.icon(
                  key: const Key('management-peek-jump'),
                  onPressed: () {
                    final id = _id;
                    _leave(() => widget.onJump(id));
                  },
                  icon: const Icon(Icons.arrow_forward, size: 16),
                  label: const ManagementText('Jump to This Message'),
                ),
              ],
            ),
          ),
      ],
    );
    return ManagementLinkScope(offline: _rooms.offline, child: content);
  }

  Widget _note(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 24),
    child: Column(
      children: [
        ManagementText(
          _gone
              ? 'This message no longer exists. It was deleted or is too old to be kept.'
              : _failed
              ? 'The message could not be loaded. Try again.'
              : 'Loading…',
          textAlign: TextAlign.center,
        ),
        if (_failed)
          TextButton(
            onPressed: () => unawaited(_load()),
            child: const ManagementText('Try Again'),
          ),
      ],
    ),
  );

  Widget _entry(
    ManagementRoomMessage message,
    ManagementAssignment? worker, {
    required bool report,
  }) {
    final told = message.target?.bot == false
        ? _rooms.worker(message.target!.id)
        : null;
    final opens = worker ?? told ?? message.terminal;
    final open = widget.openWorker;
    return ManagementRoomEntry(
      message: message,
      worker: worker,
      told: told,
      lastReport: report,
      accepting: report && _rooms.isAccepting(worker!.id),
      notAccepted: report ? _rooms.notAccepted(worker!.id) : null,
      current: report,
      answers: _rooms.message(message.replyTo),
      loaded: _rooms.messages,
      choices: switch (message.question) {
        final asked? => widget.memory.roomChoices(
          message.id,
          asked.items.length,
        ),
        _ => null,
      },
      ownAnswers: _rooms.offers('ownAnswers'),
      projectName: _rooms.ofProject(message.projectId)?.name,
      touch: widget.touch,
      localFiles: widget.localFiles,
      changes: switch (message.changes) {
        final changes? when _rooms.offers('changes') =>
          ManagementRoomChangesCard(
            messageId: message.id,
            changes: changes,
            diffs: _diffs,
            touch: widget.touch,
            load: (file) => _rooms.changeOf(message.id, file),
          ),
        _ => null,
      },
      answerWaits: _rooms.answerWaits(message.id),
      onCancelAnswer: () => _rooms.cancelAnswer(message.id),
      actions: (
        reply: null,
        checks: null,
        undo: null,
        takeBack: null,
        sendNow: null,
        cancel: null,
        retry: null,
        again: null,
        openChat: null,
        openWorker:
            open == null ||
                opens?.tabId == null ||
                opens!.state == ManagementAssignmentState.lost
            ? null
            : () => _leave(() => open(opens)),
        offersWorker: true,
        dispatchNow: null,
        commands: null,
        changedFiles: null,
        discard: null,
        check: null,
        accept:
            widget.canControl &&
                report &&
                _rooms.canFinish(worker!, decides: widget.canDecide)
            ? () => unawaited(_accept(worker))
            : null,
        stop: null,
        showProject: null,
        reclaim: null,
        takeOver: null,
        handBack: null,
        askLead: null,
        mergeUntil: report ? worker?.mergeUntil : null,
        handNow: widget.canControl && report && worker?.mergeUntil != null
            ? () => unawaited(_rooms.handNow(worker!))
            : null,
        answer: widget.canControl
            ? (choices, own) => _answer(message, choices, own)
            : null,
        resolveBotCreation: null,
        sendToAgent: widget.canControl && message.question?.agent?.send != null
            ? () => _rooms.sendToAgent(message)
            : null,
        openAskedTerminal: switch (message.question?.agent) {
          final agent? when open != null => () => _leave(
            () => open(agent.terminal),
          ),
          _ => null,
        },
        dismiss: widget.canControl && _rooms.canDismiss(message)
            ? (text) => _dismiss(message, text)
            : null,
        showQuoted: switch (message.replyTo) {
          final id? => () => _show(() => _trail.add(id)),
          _ => null,
        },
        showAlso: (id) => _show(() => _trail.add(id)),
        showReport: switch (_rooms.acceptedReport(message)) {
          final id? => () => _show(() => _trail.add(id)),
          _ => null,
        },
      ),
    );
  }
}
