import 'dart:math' as math;

import 'package:alera_web/src/features/workbench/domain/diff_options.dart';

enum DiffLineKind { context, added, removed }

typedef TextSpanRange = ({int start, int end});

/// One line of one version of a file.
class DiffLine({
  required final DiffLineKind kind,

  /// Counted from 1 in the old and the new version. Null where it is missing.
  required final int? oldNumber,
  required final int? newNumber,
  required final String text,
}) {
  /// The parts that differ from the line it replaces.
  List<TextSpanRange> changed = const [];
}

/// A row of the view: a divider between hunks, or one line on either side.
sealed class DiffRow();

class DiffDivider(final String text) extends DiffRow;

/// Where the changes of the next file start.
class DiffFileStart(final String path) extends DiffRow;

/// Something to know about the changes of a file.
class DiffNote(final String text) extends DiffRow;

class DiffPair({required final DiffLine? left, required final DiffLine? right})
    extends DiffRow {
  bool get isChange => left?.kind == .removed || right?.kind == .added;
}

/// The changes of one file, read from a patch.
class FileDiff._({
  required final List<DiffRow> _pairs,

  /// Why there is nothing to compare, such as a binary file or a new mode.
  required final List<String> notes,
}) {
  static final _header = RegExp(r'^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@');
  static const _maxCompared = 400;

  factory parse(
    String patch, {
    DiffWhitespace whitespace = DiffWhitespace.normal,
  }) {
    final rows = <DiffRow>[];
    final notes = <String>[];
    final removed = <String>[];
    final added = <String>[];
    var oldLine = 0;
    var newLine = 0;
    var inHunk = false;

    void flush() {
      for (final (left, right) in _align(removed, added, whitespace)) {
        final same =
            left != null &&
            right != null &&
            whitespace.compared(removed[left]) ==
                whitespace.compared(added[right]);
        if (same) {
          final before = DiffLine(
            kind: .context,
            oldNumber: oldLine + left,
            newNumber: newLine + right,
            text: removed[left],
          );
          final after = DiffLine(
            kind: .context,
            oldNumber: oldLine + left,
            newNumber: newLine + right,
            text: added[right],
          );
          rows.add(DiffPair(left: before, right: after));
          continue;
        }
        final before = left == null
            ? null
            : DiffLine(
                kind: .removed,
                oldNumber: oldLine + left,
                newNumber: null,
                text: removed[left],
              );
        final after = right == null
            ? null
            : DiffLine(
                kind: .added,
                oldNumber: null,
                newNumber: newLine + right,
                text: added[right],
              );
        if (before != null && after != null) {
          final (old, fresh) = changedParts(before.text, after.text);
          before.changed = old;
          after.changed = fresh;
        }
        rows.add(DiffPair(left: before, right: after));
      }
      oldLine += removed.length;
      newLine += added.length;
      removed.clear();
      added.clear();
    }

    final lines = patch.split('\n');
    if (lines.last.isEmpty) lines.removeLast();
    for (final raw in lines) {
      final line = raw.endsWith('\r') ? raw.substring(0, raw.length - 1) : raw;
      if (_header.firstMatch(line) case final header?) {
        flush();
        oldLine = int.parse(header[1]!);
        newLine = int.parse(header[2]!);
        inHunk = true;
        rows.add(DiffDivider(line));
      } else if (!inHunk || line.startsWith('diff --git ')) {
        flush();
        inHunk = false;
        if (line.startsWith('Binary files') ||
            line.startsWith('GIT binary patch') ||
            line.startsWith('old mode') ||
            line.startsWith('new mode') ||
            line.startsWith('rename ') ||
            line.startsWith('similarity ')) {
          notes.add(line);
        }
      } else if (line.startsWith('+')) {
        added.add(line.substring(1));
      } else if (line.startsWith('-')) {
        // A removal after an addition starts the next change.
        if (added.isNotEmpty) flush();
        removed.add(line.substring(1));
      } else if (!line.startsWith(r'\')) {
        flush();
        final shared = DiffLine(
          kind: .context,
          oldNumber: oldLine++,
          newNumber: newLine++,
          text: line.isEmpty ? '' : line.substring(1),
        );
        rows.add(DiffPair(left: shared, right: shared));
      }
    }
    flush();
    return ._(pairs: rows, notes: notes);
  }

  /// Puts the lines of one change side by side. With white space ignored, the
  /// lines that are then the same stay together.
  static List<(int?, int?)> _align(
    List<String> removed,
    List<String> added,
    DiffWhitespace whitespace,
  ) {
    final result = <(int?, int?)>[];
    void between(int oldStart, int oldEnd, int newStart, int newEnd) {
      final count = math.max(oldEnd - oldStart, newEnd - newStart);
      for (var i = 0; i < count; i++) {
        result.add((
          oldStart + i < oldEnd ? oldStart + i : null,
          newStart + i < newEnd ? newStart + i : null,
        ));
      }
    }

    var oldAt = 0;
    var newAt = 0;
    if (whitespace != .normal) {
      final common = _common(
        [for (final line in removed) whitespace.compared(line)],
        [for (final line in added) whitespace.compared(line)],
      );
      for (final (left, right) in common) {
        between(oldAt, left, newAt, right);
        result.add((left, right));
        oldAt = left + 1;
        newAt = right + 1;
      }
    }
    between(oldAt, removed.length, newAt, added.length);
    return result;
  }

  /// The longest common subsequence, or none when that would take too long.
  static List<(int, int)> _common(List<String> a, List<String> b) {
    if (a.isEmpty || b.isEmpty) return const [];
    if (a.length > _maxCompared || b.length > _maxCompared) {
      return [
        for (var i = 0; i < math.min(a.length, b.length); i++)
          if (a[i] == b[i]) (i, i),
      ];
    }
    final width = b.length + 1;
    final best = List.filled((a.length + 1) * width, 0);
    for (var i = a.length - 1; i >= 0; i--) {
      for (var j = b.length - 1; j >= 0; j--) {
        best[i * width + j] = a[i] == b[j]
            ? best[(i + 1) * width + j + 1] + 1
            : math.max(best[(i + 1) * width + j], best[i * width + j + 1]);
      }
    }
    final result = <(int, int)>[];
    for (var i = 0, j = 0; i < a.length && j < b.length;) {
      if (a[i] == b[j]) {
        result.add((i++, j++));
      } else if (best[(i + 1) * width + j] >= best[i * width + j + 1]) {
        i++;
      } else {
        j++;
      }
    }
    return result;
  }

  static final _word = RegExp(r'\w+|\s+|[^\w\s]', unicode: true);

  /// Which parts of two versions of a line differ, by words. Nothing is marked
  /// in lines with too little in common to be versions of each other.
  static (List<TextSpanRange>, List<TextSpanRange>) changedParts(
    String before,
    String after,
  ) {
    final a = [for (final match in _word.allMatches(before)) match[0]!];
    final b = [for (final match in _word.allMatches(after)) match[0]!];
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
    final common = [
      for (var i = 0; i < head; i++) (i, i),
      if (a.length - head - tail <= _maxCompared &&
          b.length - head - tail <= _maxCompared)
        for (final (left, right) in _common(
          a.sublist(head, a.length - tail),
          b.sublist(head, b.length - tail),
        ))
          (head + left, head + right),
      for (var i = tail; i > 0; i--) (a.length - i, b.length - i),
    ];
    final shared = common.fold(0, (sum, pair) {
      final word = a[pair.$1];
      return word.trim().isEmpty ? sum : sum + word.length;
    });
    if (shared * 4 < math.max(before.trim().length, after.trim().length)) {
      return (const [], const []);
    }
    return (
      _gaps(a, {for (final (left, _) in common) left}),
      _gaps(b, {for (final (_, right) in common) right}),
    );
  }

  static List<TextSpanRange> _gaps(List<String> words, Set<int> common) {
    final ranges = <TextSpanRange>[];
    var offset = 0;
    for (final (index, word) in words.indexed) {
      final end = offset + word.length;
      if (!common.contains(index)) {
        if (ranges.isNotEmpty && ranges.last.end == offset) {
          ranges.last = (start: ranges.last.start, end: end);
        } else {
          ranges.add((start: offset, end: end));
        }
      }
      offset = end;
    }
    return ranges;
  }

  late final int added = _count((pair) => pair.right?.kind == .added);
  late final int removed = _count((pair) => pair.left?.kind == .removed);

  int _count(bool Function(DiffPair pair) wanted) =>
      _pairs.whereType<DiffPair>().where(wanted).length;

  bool get isEmpty => _pairs.isEmpty;

  /// Old and new version beside each other.
  List<DiffRow> get sideBySide => _pairs;

  /// Both versions in one column: what was removed above what replaced it.
  late final List<DiffRow> unified = _unified();

  List<DiffRow> _unified() {
    final rows = <DiffRow>[];
    final pending = <DiffPair>[];
    void flush() {
      for (final DiffPair(:left) in pending) {
        if (left != null) rows.add(DiffPair(left: left, right: null));
      }
      for (final DiffPair(:right) in pending) {
        if (right != null) rows.add(DiffPair(left: null, right: right));
      }
      pending.clear();
    }

    for (final row in _pairs) {
      if (row is DiffPair && row.isChange) {
        pending.add(row);
      } else {
        flush();
        rows.add(row);
      }
    }
    flush();
    return rows;
  }

  /// Where each group of changed rows starts.
  static List<int> changesIn(List<DiffRow> rows) {
    final starts = <int>[];
    var inChange = false;
    for (final (index, row) in rows.indexed) {
      final change = row is DiffPair && row.isChange;
      if (change && !inChange) starts.add(index);
      inChange = change;
    }
    return starts;
  }
}
