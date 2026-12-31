import 'package:alera_management/alera_management.dart';

/// `routine` is a whole turn that Alera began and that had nothing to tell,
/// `routines` several of them in a row, and `reminder` the words Alera sent.
enum ManagementRowKind {
  message,
  tools,
  turn,
  changes,
  workers,
  routine,
  routines,
  reminder,
}

/// How a turn is going, or how it ended.
enum ManagementTurnState { running, done, interrupted, failed }

/// One visible transcript row over `messages[start, end)`.
class ManagementTranscriptRow {
  const ManagementTranscriptRow(
    this.kind,
    this.start,
    this.end, {
    required this.key,
    this.state = ManagementTurnState.done,
    this.elapsed,
    this.open = false,
    this.hasWork = false,
    this.live = false,
    this.endsAnswer = false,
    this.gap = blockGap,
    this.members = const [],
  });

  /// Between messages, and around the bar and the changes of a turn.
  static const blockGap = 16.0;

  /// Between the steps of one turn.
  static const stepGap = 8.0;

  final ManagementRowKind kind;
  final int start;
  final int end;

  /// Follows event identity, so a row keeps its state while pages shift it.
  final String key;

  /// Of the turn, on a [ManagementRowKind.turn] row.
  final ManagementTurnState state;
  final Duration? elapsed;
  final bool open;

  /// Whether a [ManagementRowKind.turn] row hides something when closed.
  final bool hasWork;

  /// A run of tools that is still growing.
  final bool live;

  /// The last words of a response that is over.
  final bool endsAnswer;

  /// Space below this row.
  final double gap;

  /// The keys of the turns a [ManagementRowKind.routines] row stands for.
  final List<String> members;

  bool covers(int index) =>
      kind != ManagementRowKind.turn &&
      kind != ManagementRowKind.changes &&
      kind != ManagementRowKind.workers &&
      start <= index &&
      index < end;

  ManagementTranscriptRow _spaced(double gap) => ManagementTranscriptRow(
    kind,
    start,
    end,
    key: key,
    state: state,
    elapsed: elapsed,
    open: open,
    hasWork: hasWork,
    live: live,
    endsAnswer: endsAnswer,
    gap: gap,
    members: members,
  );
}

/// A turn of Alera that had nothing to tell, from its message at [start] to
/// the line that ends it at [finish].
typedef _Quiet = ({int start, int finish});

// Bound each run so a long history never builds every call in one widget.
const _maxToolRun = 24;

String? _generation(ManagementMessage message) {
  final key = message.tool?.key ?? message.key;
  final separator = key?.indexOf(':') ?? -1;
  return separator > 0 ? key!.substring(0, separator) : null;
}

String _messageKey(ManagementMessage message, int index) =>
    message.key ?? message.tool?.key ?? '$index';

ManagementTurnState managementTurnState(String reason) => switch (reason) {
  'end_turn' => ManagementTurnState.done,
  'cancelled' || 'interrupted' => ManagementTurnState.interrupted,
  _ => ManagementTurnState.failed,
};

/// Where the thoughts at the end of a running turn begin. The activity line
/// stands for them until something follows.
int managementLiveThoughts(List<ManagementMessage> messages) {
  var start = messages.length;
  while (start > 0 && messages[start - 1].kind == 'thought') {
    start--;
  }
  return start;
}

/// Display-only rows. Consecutive tool calls and the thoughts between them
/// share one row. A turn that is over shows its last words, and the bar of the
/// turn opens the rest. With [live], the last turn is still running. The lines
/// of actions in [workers] become one row below the answer.
List<ManagementTranscriptRow> managementTranscriptRows(
  List<ManagementMessage> messages, {
  Set<String> openTurns = const {},
  bool live = false,
  Set<String> workers = const {},
}) {
  final rows = <ManagementTranscriptRow>[];

  bool isWorker(int index) => workers.contains(messages[index].actionId);

  // Answers that only say that there is nothing to tell are not shown, but
  // only below a message of Alera. A message of the user ends that.
  final silent = <int>{};
  final quiet = <int, _Quiet>{};
  var notice = -1;
  var plain = true;
  var said = false;
  for (var i = 0; i < messages.length; i++) {
    final message = messages[i];
    if (message.startsTurn) {
      notice = message.kind == 'notice' ? i : -1;
      (plain, said) = (true, false);
    } else if (notice < 0) {
      continue;
    } else if (message.turnEnd != null) {
      if (plain && said && message.turnEnd == 'end_turn') {
        quiet[notice] = (start: notice, finish: i);
      }
      notice = -1;
    } else if (message.kind == 'assistant' &&
        (managementIsAllWell(message.text) ||
            live &&
                i == messages.length - 1 &&
                managementBeginsAllWell(message.text))) {
      silent.add(i);
      said = true;
    } else if (message.kind != 'thought' &&
            (message.tool == null || message.tool!.files.isNotEmpty) ||
        isWorker(i)) {
      plain = false;
    }
  }

  void addWorkers(int start, int end) {
    for (var i = start; i < end; i++) {
      if (!isWorker(i)) continue;
      rows.add(
        ManagementTranscriptRow(
          ManagementRowKind.workers,
          start,
          end,
          key: 'workers-${_messageKey(messages[i], i)}',
        ),
      );
      return;
    }
  }

  void addMessage(int index, {bool endsAnswer = false}) {
    if (silent.contains(index)) return;
    rows.add(
      ManagementTranscriptRow(
        ManagementRowKind.message,
        index,
        index + 1,
        key: _messageKey(messages[index], index),
        endsAnswer: endsAnswer,
      ),
    );
  }

  void addWork(int start, int end, {int last = -1, bool growing = false}) {
    while (start < end) {
      if (isWorker(start) || silent.contains(start)) {
        start++;
        continue;
      }
      if (messages[start].tool == null) {
        addMessage(start, endsAnswer: start == last);
        start++;
        continue;
      }
      final generation = _generation(messages[start]);
      var next = start + 1;
      for (
        var i = next;
        generation != null &&
            i < end &&
            i - start < _maxToolRun &&
            _generation(messages[i]) == generation;
        i++
      ) {
        if (messages[i].tool != null) {
          next = i + 1;
        } else if (messages[i].kind != 'thought') {
          break;
        }
      }
      rows.add(
        ManagementTranscriptRow(
          ManagementRowKind.tools,
          start,
          next,
          key: _messageKey(messages[start], start),
          live: growing && next == end,
        ),
      );
      start = next;
    }
  }

  /// The last words from [start], or `end..end` when nothing was said.
  (int, int) answer(int start, int end) {
    var tail = end;
    while (tail > start && messages[tail - 1].kind != 'assistant') {
      tail--;
    }
    if (tail == start) return (end, end);
    var first = tail - 1;
    while (first > start && messages[first - 1].kind == 'assistant') {
      first--;
    }
    return (first, tail);
  }

  void addTurn(int start, int finish) {
    final end = messages[finish];
    final (first, tail) = answer(start, finish);
    final shown = [
      for (var i = start; i < finish; i++)
        if (i >= first && i < tail && !silent.contains(i) ||
            messages[i].kind == 'status' && !isWorker(i))
          i,
    ];
    final state = managementTurnState(end.turnEnd!);
    final hidden = [
      for (var i = start; i < finish; i++)
        if (isWorker(i) || silent.contains(i)) i,
    ].length;
    final hasWork = shown.length + hidden < finish - start;
    final key = 'turn-${_messageKey(end, finish)}';
    final open = hasWork && openTurns.contains(key);
    if (hasWork ||
        end.turnElapsed != null ||
        state == ManagementTurnState.interrupted) {
      rows.add(
        ManagementTranscriptRow(
          ManagementRowKind.turn,
          start,
          finish,
          key: key,
          state: state,
          elapsed: end.turnElapsed,
          open: open,
          hasWork: hasWork,
        ),
      );
    }
    if (open) {
      addWork(start, finish, last: tail - 1);
    } else {
      for (final index in shown) {
        addMessage(index, endsAnswer: index == tail - 1);
      }
    }
    for (var i = start; i < finish; i++) {
      if (messages[i].tool?.files.isNotEmpty != true) continue;
      rows.add(
        ManagementTranscriptRow(
          ManagementRowKind.changes,
          start,
          finish,
          key: 'changes-${_messageKey(end, finish)}',
        ),
      );
      break;
    }
    addWorkers(start, finish);
    // The bar already says that a turn ended or was stopped by a person.
    if (end.turnEnd != 'end_turn' && end.turnEnd != 'cancelled') {
      addMessage(finish);
    }
  }

  void addOpenEnd(int start, int end) {
    addWork(start, end, last: answer(start, end).$2 - 1);
    addWorkers(start, end);
  }

  var start = 0;
  for (var i = 0; i < messages.length; i++) {
    if (messages[i].startsTurn) {
      addOpenEnd(start, i);
      if (quiet[i] != null) {
        i = _addQuiet(rows, messages, quiet, i, openTurns, addWork);
      } else {
        addMessage(i);
      }
      start = i + 1;
    } else if (messages[i].turnEnd != null) {
      addTurn(start, i);
      start = i + 1;
    }
  }
  if (live) {
    final user = start > 0 ? messages[start - 1] : null;
    if (user?.startsTurn == true || start < messages.length) {
      rows.add(
        ManagementTranscriptRow(
          ManagementRowKind.turn,
          start,
          start,
          key: 'live-${user == null ? 'first' : _messageKey(user, start - 1)}',
          state: ManagementTurnState.running,
        ),
      );
    }
    final end = managementLiveThoughts(messages);
    addWork(start, end < start ? start : end, growing: true);
    addWorkers(start, messages.length);
  } else {
    addOpenEnd(start, messages.length);
  }

  bool quietRow(ManagementTranscriptRow row) =>
      row.kind == ManagementRowKind.routine ||
      row.kind == ManagementRowKind.routines;
  bool step(ManagementTranscriptRow row) =>
      row.kind == ManagementRowKind.tools ||
      row.kind == ManagementRowKind.message &&
          !messages[row.start].startsTurn &&
          messages[row.start].kind != 'status';
  for (var i = 0; i + 1 < rows.length; i++) {
    final row = rows[i];
    final close =
        quietRow(row) && (quietRow(rows[i + 1]) || row.open) ||
        row.kind == ManagementRowKind.reminder ||
        // The actions below a message already keep the bar away from it.
        rows[i + 1].kind == ManagementRowKind.turn ||
        (step(row) && !row.endsAnswer ||
                row.kind == ManagementRowKind.turn &&
                    (row.open || row.state == ManagementTurnState.running)) &&
            step(rows[i + 1]);
    if (close) rows[i] = row._spaced(ManagementTranscriptRow.stepGap);
  }
  return rows;
}

bool _isRoutine(List<ManagementMessage> messages, _Quiet turn) =>
    messages[turn.start].reminder?.routine == true;

/// Adds the line of the quiet turn that begins at [first], or one line for all
/// quiet routine turns that follow each other from there. Returns the index of
/// the last message the line stands for.
int _addQuiet(
  List<ManagementTranscriptRow> rows,
  List<ManagementMessage> messages,
  Map<int, _Quiet> quiet,
  int first,
  Set<String> openTurns,
  void Function(int start, int end) addWork,
) {
  final turns = [quiet[first]!];
  if (_isRoutine(messages, turns.first)) {
    while (true) {
      final next = quiet[turns.last.finish + 1];
      if (next == null || !_isRoutine(messages, next)) break;
      turns.add(next);
    }
  }
  String keyOf(_Quiet turn) =>
      'routine-${_messageKey(messages[turn.start], turn.start)}';

  void addTurn(_Quiet turn) {
    final key = keyOf(turn);
    final open = openTurns.contains(key);
    rows.add(
      ManagementTranscriptRow(
        ManagementRowKind.routine,
        turn.start,
        turn.finish + 1,
        key: key,
        elapsed: messages[turn.finish].turnElapsed,
        open: open,
      ),
    );
    if (!open) return;
    rows.add(
      ManagementTranscriptRow(
        ManagementRowKind.reminder,
        turn.start,
        turn.start + 1,
        key: _messageKey(messages[turn.start], turn.start),
      ),
    );
    addWork(turn.start + 1, turn.finish);
  }

  if (turns.length == 1) {
    addTurn(turns.single);
  } else {
    // Any member keeps the line open when an earlier page or a later turn
    // joins it.
    final members = [for (final turn in turns) 'group-${keyOf(turn)}'];
    final open = members.any(openTurns.contains);
    rows.add(
      ManagementTranscriptRow(
        ManagementRowKind.routines,
        turns.first.start,
        turns.last.finish + 1,
        key: members.first,
        open: open,
        members: members,
      ),
    );
    if (open) turns.forEach(addTurn);
  }
  return turns.last.finish;
}
