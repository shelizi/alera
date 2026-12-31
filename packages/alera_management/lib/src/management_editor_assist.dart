/// How an editor assistant is asked for a change and how its answer is read and
/// placed. The rules are written down in `docs/chat-editor-context-20261231.md`
/// and its test data is shared with the GPUI app.
library;

/// This is an agreement with the Agent, not a limit on what it may do.
String managementEditAsk(String editId, {String instructions = ''}) =>
    'If the user wants the file in the editor changed, answer with one fenced '
    'block of at least four backticks, longer than any line of backticks in '
    'it, tagged alera-edit:$editId, that holds the replacement for the '
    'selection, or the text to insert at the cursor when nothing is selected. '
    'The editor shows it as a difference and writes it only when the user '
    'accepts, so do not edit that file yourself. Questions, other files and '
    'other work are handled as usual.'
    '${instructions.isEmpty ? '' : '\n$instructions'}';

final _fence = RegExp(r'^(`{3,})(.*)$');
final _editTag = RegExp(r'^alera-edit:([A-Za-z0-9-]+)[ \t]*$');

/// The last proposal in [reply], with what is said around it. An answer
/// without a well formed block is only an answer.
({String answer, String? proposal, String? editId}) managementEditReply(
  String reply,
) {
  final lines = reply.split('\n');
  var fence = 0;
  var opened = 0;
  var info = '';
  ({int first, int last, String id})? found;
  var size = 0;
  var endedEarly = false;
  for (final (index, raw) in lines.indexed) {
    final match = _fence.firstMatch(raw.trimRight());
    if (match == null) continue;
    final length = match[1]!.length;
    if (fence == 0) {
      (fence, opened, info) = (length, index, match[2]!);
      // Such a block after a change was probably its real closing fence.
      if (found != null && info.isEmpty && length >= size) endedEarly = true;
    } else if (length >= fence && match[2]!.isEmpty) {
      final tag = fence >= 4 ? _editTag.firstMatch(info) : null;
      if (tag != null) {
        found = (first: opened, last: index, id: tag[1]!);
        size = fence;
        endedEarly = false;
      }
      fence = 0;
    }
  }
  // A fence left over means that the content ended somewhere else than meant.
  if (found == null || fence != 0 || endedEarly) {
    return (answer: reply, proposal: null, editId: null);
  }
  return (
    answer: [
      ...lines.take(found.first),
      ...lines.skip(found.last + 1),
    ].join('\n').trim(),
    proposal: lines.sublist(found.first + 1, found.last).join('\n'),
    editId: found.id,
  );
}

/// Where the text from [start] to [end] of [captured] is in [current], or null
/// when that cannot be told for certain.
(int, int)? managementEditPlace(
  String captured,
  int start,
  int end,
  String current,
) {
  if (current == captured) return (start, end);
  if (start == end) return null;
  var from = _lineStart(captured, start);
  var to = _lineEnd(captured, end);
  for (var i = 0; i < 3; i++) {
    if (from > 0) from = _lineStart(captured, from - 1);
    if (to < captured.length) to = _lineEnd(captured, to + 1);
  }
  final anchor = captured.substring(from, to);
  int? found;
  for (
    var at = current.indexOf(anchor);
    at >= 0;
    at = current.indexOf(anchor, at + 1)
  ) {
    // Whole lines only, or a short file matches inside of one.
    final after = at + anchor.length;
    final whole =
        (at == 0 || current[at - 1] == '\n') &&
        (after == current.length ||
            anchor.endsWith('\n') ||
            current[after] == '\n' ||
            current[after] == '\r');
    if (!whole) continue;
    if (found != null) return null;
    found = at;
  }
  return found == null ? null : (found + start - from, found + end - from);
}

int _lineStart(String text, int at) =>
    at <= 0 ? 0 : text.lastIndexOf('\n', at - 1) + 1;

int _lineEnd(String text, int at) {
  final next = text.indexOf('\n', at);
  return next < 0 ? text.length : next;
}

/// What goes into [text] for a proposal that replaces [start] to [end].
String managementEditInsertion(
  String text,
  int start,
  int end,
  String proposal,
) {
  final newline = text.contains('\r\n') ? '\r\n' : '\n';
  final inserted = proposal.replaceAll('\r\n', '\n').replaceAll('\n', newline);
  if (proposal.isEmpty || inserted.endsWith('\n')) return inserted;
  final wholeLines = start < end
      ? text.substring(start, end).endsWith('\n')
      : (start == 0 || text[start - 1] == '\n') &&
            start < text.length &&
            text[start] != '\n' &&
            text[start] != '\r';
  return wholeLines ? '$inserted$newline' : inserted;
}

/// The lines that go and come when [inserted] replaces [start] to [end].
/// [line] is the first line that goes, or before which the new ones appear,
/// counted from 0.
({int line, List<String> removed, List<String> added}) managementEditLines(
  String text,
  int start,
  int end,
  String inserted,
) {
  final from = _lineStart(text, start);
  final to = end > start && text[end - 1] == '\n'
      ? end
      : (_lineEnd(text, end) + 1).clamp(0, text.length);
  List<String> split(String block) => block.isEmpty
      ? const []
      : (block.endsWith('\n') ? block.substring(0, block.length - 1) : block)
            .split('\n')
            .map((line) => line.replaceAll('\r', ''))
            .toList();
  final before = split(text.substring(from, to));
  final after = split(
    '${text.substring(from, start)}$inserted${text.substring(end, to)}',
  );
  var same = 0;
  while (same < before.length &&
      same < after.length &&
      before[same] == after[same]) {
    same++;
  }
  var tail = 0;
  while (tail < before.length - same &&
      tail < after.length - same &&
      before[before.length - 1 - tail] == after[after.length - 1 - tail]) {
    tail++;
  }
  return (
    line: '\n'.allMatches(text.substring(0, from)).length + same,
    removed: before.sublist(same, before.length - tail),
    added: after.sublist(same, after.length - tail),
  );
}

/// Under which key unsaved text counts as received by the group chat, or null
/// when it has to be sent again every time.
String? managementRoomSentKey(List<String> recipients, {bool starts = false}) =>
    starts || recipients.length != 1 ? null : 'room:${recipients.single}';
