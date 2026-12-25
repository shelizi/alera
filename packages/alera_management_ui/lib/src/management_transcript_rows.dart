import 'package:alera_management/alera_management.dart';

enum ManagementRowKind { message, tools, turn, changes, workers }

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

  bool covers(int index) =>
      (kind == ManagementRowKind.message || kind == ManagementRowKind.tools) &&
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
  );
}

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

  void addMessage(int index, {bool endsAnswer = false}) => rows.add(
    ManagementTranscriptRow(
      ManagementRowKind.message,
      index,
      index + 1,
      key: _messageKey(messages[index], index),
      endsAnswer: endsAnswer,
    ),
  );

  void addWork(int start, int end, {int last = -1, bool growing = false}) {
    while (start < end) {
      if (isWorker(start)) {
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
        if (i >= first && i < tail ||
            messages[i].kind == 'status' && !isWorker(i))
          i,
    ];
    final state = managementTurnState(end.turnEnd!);
    final hidden = [
      for (var i = start; i < finish; i++)
        if (isWorker(i)) i,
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
      addMessage(i);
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

  bool step(ManagementTranscriptRow row) =>
      row.kind == ManagementRowKind.tools ||
      row.kind == ManagementRowKind.message &&
          !messages[row.start].startsTurn &&
          messages[row.start].kind != 'status';
  for (var i = 0; i + 1 < rows.length; i++) {
    final row = rows[i];
    final close =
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
