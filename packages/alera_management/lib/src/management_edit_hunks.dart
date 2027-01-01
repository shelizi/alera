/// The changes of one proposal, each accepted or discarded on its own. The
/// rules are in `docs/chat-editor-context-20261231.md` and the test data,
/// `hunks.json`, is shared with the GPUI app.
///
/// Lines are the text split at `\n`, so a `\r` stays with its line and joining
/// them gives the text back.
library;

import 'management_editor_assist.dart';

const _searchMark = '<<<<<<< SEARCH';

/// Not the bare `=======` of a merge conflict, which a search may well hold.
const _splitMark = '======= WITH';
const _replaceMark = '>>>>>>> REPLACE';

/// [removed] lines from [line], counted from 0, give way to [added] ones.
typedef ManagementHunk = ({int line, List<String> removed, List<String> added});

/// What [text] would become with [proposal]: either the replacement of [start]
/// to [end], or search and replace parts for any place of the file. Null when
/// a part is not well formed or its search text is not there exactly once.
String? managementEditResult(String text, int start, int end, String proposal) {
  if (!proposal.startsWith(_searchMark)) {
    return text.replaceRange(
      start,
      end,
      managementEditInsertion(text, start, end, proposal),
    );
  }
  final lines = text.split('\n');
  final plain = [for (final line in lines) _plain(line)];
  final newline = text.contains('\r\n') ? '\r' : '';
  final parts = <({int at, int length, List<String> added})>[];
  final said = proposal.split('\n').map(_plain).toList();
  var index = 0;
  while (index < said.length) {
    if (said[index].trim().isEmpty) {
      index++;
      continue;
    }
    if (said[index] != _searchMark) return null;
    final close = said.indexOf(_replaceMark, index + 1);
    if (close < 0) return null;
    // A mark inside a part would cut it somewhere else than meant.
    final inside = said.sublist(index + 1, close);
    final split = index + 1 + inside.indexOf(_splitMark);
    if (split <= index ||
        inside.contains(_searchMark) ||
        inside.where((line) => line == _splitMark).length != 1) {
      return null;
    }
    final search = said.sublist(index + 1, split);
    if (search.isEmpty) return null;
    final at = _onlyPlace(plain, search);
    if (at == null) return null;
    parts.add((
      at: at,
      length: search.length,
      added: [
        for (final line in said.sublist(split + 1, close)) '$line$newline',
      ],
    ));
    index = close + 1;
  }
  parts.sort((a, b) => b.at.compareTo(a.at));
  var above = lines.length;
  for (final part in parts) {
    if (part.at + part.length > above) return null;
    above = part.at;
    // The last line of the file has no line break to keep.
    final last = part.at + part.length == lines.length;
    final added = [...part.added];
    if (last && added.isNotEmpty) added[added.length - 1] = _plain(added.last);
    lines.replaceRange(part.at, part.at + part.length, added);
  }
  return lines.join('\n');
}

String _plain(String line) =>
    line.endsWith('\r') ? line.substring(0, line.length - 1) : line;

/// Where [part] is in [lines], when that is one place.
int? _onlyPlace(List<String> lines, List<String> part) {
  int? found;
  for (var at = 0; at + part.length <= lines.length; at++) {
    var same = true;
    for (var i = 0; same && i < part.length; i++) {
      same = lines[at + i] == part[i];
    }
    if (!same) continue;
    if (found != null) return null;
    found = at;
  }
  return found;
}

/// The places where [after] differs from [before].
List<ManagementHunk> managementEditHunks(String before, String after) {
  final a = before.split('\n');
  final b = after.split('\n');
  var head = 0;
  while (head < a.length && head < b.length && a[head] == b[head]) {
    head++;
  }
  var tail = 0;
  while (tail < a.length - head &&
      tail < b.length - head &&
      a[a.length - 1 - tail] == b[b.length - 1 - tail]) {
    tail++;
  }
  final n = a.length - head - tail;
  final m = b.length - head - tail;
  if (n == 0 && m == 0) return const [];
  // A rewrite this large is one change.
  if (n * m > 4000000) {
    return [
      (
        line: head,
        removed: a.sublist(head, head + n),
        added: b.sublist(head, head + m),
      ),
    ];
  }
  // How many lines the rest of both have in common.
  final common = List.generate(n + 1, (_) => List.filled(m + 1, 0));
  for (var i = n - 1; i >= 0; i--) {
    for (var j = m - 1; j >= 0; j--) {
      common[i][j] = a[head + i] == b[head + j]
          ? common[i + 1][j + 1] + 1
          : common[i + 1][j] >= common[i][j + 1]
          ? common[i + 1][j]
          : common[i][j + 1];
    }
  }
  final hunks = <ManagementHunk>[];
  var i = 0;
  var j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && a[head + i] == b[head + j]) {
      i++;
      j++;
      continue;
    }
    final (fromI, fromJ) = (i, j);
    while ((i < n || j < m) &&
        !(i < n && j < m && a[head + i] == b[head + j])) {
      if (j >= m || i < n && common[i + 1][j] >= common[i][j + 1]) {
        i++;
      } else {
        j++;
      }
    }
    hunks.add((
      line: head + fromI,
      removed: a.sublist(head + fromI, head + i),
      added: b.sublist(head + fromJ, head + j),
    ));
  }
  return hunks;
}

/// The changes of a proposal that still wait, in the text they were made for.
class ManagementEditReview {
  const ManagementEditReview(this.base, this.hunks);

  /// Null when [proposal] cannot be placed in [text].
  static ManagementEditReview? of(
    String text,
    int start,
    int end,
    String proposal,
  ) {
    final result = managementEditResult(text, start, end, proposal);
    return result == null
        ? null
        : ManagementEditReview(text, managementEditHunks(text, result));
  }

  static const _context = 3;

  final String base;
  final List<ManagementHunk> hunks;

  bool get isEmpty => hunks.isEmpty;

  /// The line of [current] where each change belongs, null where that cannot
  /// be told for certain: its surroundings have to occur once in the text it
  /// was made for and once in [current], and no two may meet.
  List<int?> places(String current) {
    if (current == base) return [for (final hunk in hunks) hunk.line];
    final was = [for (final line in base.split('\n')) _plain(line)];
    final now = [for (final line in current.split('\n')) _plain(line)];
    final found = [
      for (final hunk in hunks)
        () {
          final end = hunk.line + hunk.removed.length;
          final from = (hunk.line - _context).clamp(0, was.length);
          final to = (end + _context).clamp(0, was.length);
          final around = was.sublist(from, to);
          if (_onlyPlace(was, around) == null) return null;
          final at = _onlyPlace(now, around);
          return at == null ? null : at + hunk.line - from;
        }(),
    ];
    final met = <int>{};
    for (var i = 0; i < hunks.length; i++) {
      for (var j = i + 1; j < hunks.length; j++) {
        final (a, b) = (found[i], found[j]);
        if (a == null || b == null) continue;
        if (a == b ||
            a < b + hunks[j].removed.length &&
                b < a + hunks[i].removed.length) {
          met.addAll([i, j]);
        }
      }
    }
    return [
      for (final (index, line) in found.indexed)
        met.contains(index) ? null : line,
    ];
  }

  int? lineIn(String current, int index) => places(current)[index];

  /// [text] with change [index] at [line].
  static String _with(String text, ManagementHunk hunk, int line) {
    final lines = text.split('\n')
      ..replaceRange(line, line + hunk.removed.length, hunk.added);
    return lines.join('\n');
  }

  /// [current] with change [index] made, and what then still waits.
  ({String text, ManagementEditReview rest})? accept(
    String current,
    int index,
  ) {
    final line = lineIn(current, index);
    if (line == null) return null;
    final hunk = hunks[index];
    final shift = hunk.added.length - hunk.removed.length;
    return (
      text: _with(current, hunk, line),
      rest: ManagementEditReview(_with(base, hunk, hunk.line), [
        for (final (other, one) in hunks.indexed)
          if (other != index)
            one.line < hunk.line
                ? one
                : (
                    line: one.line + shift,
                    removed: one.removed,
                    added: one.added,
                  ),
      ]),
    );
  }

  /// [current] with every change that waits, or null when one has no place.
  String? acceptAll(String current) {
    final found = <(int, ManagementHunk)>[];
    for (final (index, line) in places(current).indexed) {
      if (line == null) return null;
      found.add((line, hunks[index]));
    }
    found.sort((a, b) => b.$1.compareTo(a.$1));
    var text = current;
    for (final (line, hunk) in found) {
      text = _with(text, hunk, line);
    }
    return text;
  }

  ManagementEditReview discard(int index) =>
      ManagementEditReview(base, [...hunks]..removeAt(index));
}

/// The one part of [before] to replace so that it reads [after], in UTF-16.
({int start, int end, String inserted}) managementEditSplice(
  String before,
  String after,
) {
  bool low(String text, int at) =>
      at < text.length && (text.codeUnitAt(at) & 0xfc00) == 0xdc00;
  var start = 0;
  while (start < before.length &&
      start < after.length &&
      before.codeUnitAt(start) == after.codeUnitAt(start)) {
    start++;
  }
  // Never inside a character.
  if (start > 0 && (low(before, start) || low(after, start))) start--;
  var tail = 0;
  while (tail < before.length - start &&
      tail < after.length - start &&
      before.codeUnitAt(before.length - 1 - tail) ==
          after.codeUnitAt(after.length - 1 - tail)) {
    tail++;
  }
  if (tail > 0 && low(before, before.length - tail)) tail--;
  return (
    start: start,
    end: before.length - tail,
    inserted: after.substring(start, after.length - tail),
  );
}
