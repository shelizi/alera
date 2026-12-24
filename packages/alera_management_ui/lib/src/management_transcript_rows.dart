import 'package:alera_management/alera_management.dart';

enum ManagementRowKind { message, tools, turn }

/// One visible transcript row over `messages[start, end)`.
class ManagementTranscriptRow {
  const ManagementTranscriptRow(
    this.kind,
    this.start,
    this.end, {
    required this.key,
    this.elapsed,
    this.open = false,
  });
  final ManagementRowKind kind;
  final int start;
  final int end;

  /// Follows event identity, so a row keeps its state while pages shift it.
  final String key;

  /// How long the finished turn ran, on a [ManagementRowKind.turn] row.
  final Duration? elapsed;
  final bool open;

  /// A turn that only answered has nothing to open.
  bool get hasWork => end > start;
}

// Bound each run so a long history never builds every call in one widget.
const _maxToolRun = 24;

String? _generation(ManagementMessage message) {
  final key = message.tool?.key;
  final separator = key?.indexOf(':') ?? -1;
  return separator > 0 ? key!.substring(0, separator) : null;
}

String _messageKey(ManagementMessage message, int index) =>
    message.key ?? message.tool?.key ?? '$index';

/// Display-only rows. Consecutive tool calls share one row, and a turn that
/// ended normally with an answer folds the work before that answer behind one
/// row. Nothing is folded in a turn that failed, was cancelled or still runs.
List<ManagementTranscriptRow> managementTranscriptRows(
  List<ManagementMessage> messages, {
  Set<String> openTurns = const {},
}) {
  final rows = <ManagementTranscriptRow>[];

  void addWork(int start, int end) {
    while (start < end) {
      var next = start + 1;
      final generation = _generation(messages[start]);
      final tools = messages[start].tool != null;
      while (tools &&
          generation != null &&
          next < end &&
          next - start < _maxToolRun &&
          messages[next].tool != null &&
          _generation(messages[next]) == generation) {
        next++;
      }
      rows.add(
        ManagementTranscriptRow(
          tools ? ManagementRowKind.tools : ManagementRowKind.message,
          start,
          next,
          key: _messageKey(messages[start], start),
        ),
      );
      start = next;
    }
  }

  void addTurn(int start, int finish) {
    final end = messages[finish];
    // Host notes may follow the answer; they do not make it part of the work.
    var tail = finish;
    while (tail > start && messages[tail - 1].kind == 'status') {
      tail--;
    }
    var answer = tail;
    while (answer > start && messages[answer - 1].kind == 'assistant') {
      answer--;
    }
    final folds = end.turnEnd == 'end_turn' && answer < tail;
    if (!folds) {
      addWork(start, finish);
    }
    if (end.turnEnd != 'end_turn') {
      rows.add(
        ManagementTranscriptRow(
          ManagementRowKind.message,
          finish,
          finish + 1,
          key: _messageKey(end, finish),
        ),
      );
      return;
    }
    final hasWork = folds && answer > start;
    if (hasWork || end.turnElapsed != null) {
      final key = 'turn-${_messageKey(end, finish)}';
      final open = hasWork && openTurns.contains(key);
      rows.add(
        ManagementTranscriptRow(
          ManagementRowKind.turn,
          hasWork ? start : answer,
          answer,
          key: key,
          elapsed: end.turnElapsed,
          open: open,
        ),
      );
      if (open) addWork(start, answer);
    }
    if (folds) addWork(answer, finish);
  }

  var start = 0;
  for (var i = 0; i < messages.length; i++) {
    if (messages[i].kind == 'user') {
      addWork(start, i);
      addWork(i, i + 1);
      start = i + 1;
    } else if (messages[i].turnEnd != null) {
      addTurn(start, i);
      start = i + 1;
    }
  }
  addWork(start, messages.length);
  return rows;
}
