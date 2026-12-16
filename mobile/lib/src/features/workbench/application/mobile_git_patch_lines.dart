import 'dart:convert';
import 'dart:typed_data';

enum MobileGitPatchLineKind { header, hunk, added, removed, context }

typedef MobileGitPatchRange = ({int start, int end});

class const MobileGitPatchLine({
  required final String text,
  required final MobileGitPatchLineKind kind,
  final List<MobileGitPatchRange> changedRanges = const [],
  final int? oldLineNumber,
  final int? newLineNumber,
}) {
  int? get changedStart => changedRanges.firstOrNull?.start;
  int? get changedEnd => changedRanges.lastOrNull?.end;
}

/// Keep the original line markers for accurate copy/paste. File headers
/// `+++` and `---` are not actual added/removed source lines.
List<MobileGitPatchLine> classifyMobileGitPatchLines(String patch) {
  final lines = <MobileGitPatchLine>[];
  final hunkPattern = RegExp(r'^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@');
  int? oldNumber;
  int? newNumber;
  for (final text in const LineSplitter().convert(patch)) {
    final hunk = hunkPattern.firstMatch(text);
    if (hunk != null) {
      oldNumber = int.parse(hunk.group(1)!);
      newNumber = int.parse(hunk.group(2)!);
      lines.add(MobileGitPatchLine(text: text, kind: .hunk));
      continue;
    }
    if (text.startsWith('diff --git ')) {
      oldNumber = null;
      newNumber = null;
    }
    final inHunk = oldNumber != null && newNumber != null;
    final kind = switch (text) {
      final value when value.startsWith('@@') => MobileGitPatchLineKind.hunk,
      final value
          when !inHunk &&
              (value.startsWith('diff --git ') ||
                  value.startsWith('index ') ||
                  value.startsWith('--- ') ||
                  value.startsWith('+++ ')) =>
        MobileGitPatchLineKind.header,
      final value when value.startsWith('+') => MobileGitPatchLineKind.added,
      final value when value.startsWith('-') => MobileGitPatchLineKind.removed,
      _ => MobileGitPatchLineKind.context,
    };
    final oldAt = inHunk && (kind == .removed || text.startsWith(' '))
        ? oldNumber
        : null;
    final newAt = inHunk && (kind == .added || text.startsWith(' '))
        ? newNumber
        : null;
    lines.add(
      MobileGitPatchLine(
        text: text,
        kind: kind,
        oldLineNumber: oldAt,
        newLineNumber: newAt,
      ),
    );
    if (oldAt != null) oldNumber = oldAt + 1;
    if (newAt != null) newNumber = newAt + 1;
  }
  // Only equal-size, small contiguous -/+ groups have unambiguous line pairs.
  // Unequal groups, moves and long lines retain the existing whole-line colors.
  final budget = _IntralineBudget(1024 * 1024);
  for (var index = 0; index < lines.length;) {
    if (lines[index].kind != MobileGitPatchLineKind.removed) {
      index++;
      continue;
    }
    var firstAdded = index;
    while (firstAdded < lines.length &&
        lines[firstAdded].kind == MobileGitPatchLineKind.removed) {
      firstAdded++;
    }
    var end = firstAdded;
    while (end < lines.length &&
        lines[end].kind == MobileGitPatchLineKind.added) {
      end++;
    }
    final count = firstAdded - index;
    if (count == end - firstAdded && count <= 8) {
      for (var pair = 0; pair < count; pair++) {
        final removed = lines[index + pair];
        final added = lines[firstAdded + pair];
        final bounds = _changedUnicodeRanges(removed.text, added.text, budget);
        if (bounds == null) continue;
        lines[index + pair] = MobileGitPatchLine(
          text: removed.text,
          kind: removed.kind,
          changedRanges: bounds.$1,
          oldLineNumber: removed.oldLineNumber,
          newLineNumber: removed.newLineNumber,
        );
        lines[firstAdded + pair] = MobileGitPatchLine(
          text: added.text,
          kind: added.kind,
          changedRanges: bounds.$2,
          oldLineNumber: added.oldLineNumber,
          newLineNumber: added.newLineNumber,
        );
      }
    }
    index = end;
  }
  return lines;
}

final class _IntralineBudget {
  _IntralineBudget(this.remaining);
  int remaining;
}

List<int> _utf16Offsets(List<int> runes) {
  final offsets = <int>[1]; // Include the original diff marker.
  for (final rune in runes) {
    offsets.add(offsets.last + (rune > 0xffff ? 2 : 1));
  }
  return offsets;
}

/// Match common prefix/suffix, then use a bounded LCS to retain equal runs
/// inside multiple distinct edits. One patch has a shared work budget; long
/// or highly complex pairs fall back to a single changed interval. The
/// original UTF-16 strings and line numbers are never altered.
(List<MobileGitPatchRange>, List<MobileGitPatchRange>)? _changedUnicodeRanges(
  String oldLine,
  String newLine,
  _IntralineBudget budget,
) {
  if (oldLine.length > 4096 || newLine.length > 4096) return null;
  final oldRunes = oldLine.substring(1).runes.toList(growable: false);
  final newRunes = newLine.substring(1).runes.toList(growable: false);
  var commonPrefix = 0;
  while (commonPrefix < oldRunes.length &&
      commonPrefix < newRunes.length &&
      oldRunes[commonPrefix] == newRunes[commonPrefix]) {
    commonPrefix++;
  }
  if (commonPrefix == oldRunes.length && commonPrefix == newRunes.length) {
    return null;
  }
  var commonSuffix = 0;
  while (commonSuffix < oldRunes.length - commonPrefix &&
      commonSuffix < newRunes.length - commonPrefix &&
      oldRunes[oldRunes.length - 1 - commonSuffix] ==
          newRunes[newRunes.length - 1 - commonSuffix]) {
    commonSuffix++;
  }
  final oldOffsets = _utf16Offsets(oldRunes);
  final newOffsets = _utf16Offsets(newRunes);
  final oldLength = oldRunes.length - commonPrefix - commonSuffix;
  final newLength = newRunes.length - commonPrefix - commonSuffix;

  List<MobileGitPatchRange> range(List<int> offsets, int start, int length) =>
      length == 0
      ? const []
      : List.unmodifiable([
          (start: offsets[start], end: offsets[start + length]),
        ]);
  final fallback = (
    range(oldOffsets, commonPrefix, oldLength),
    range(newOffsets, commonPrefix, newLength),
  );
  final cells = (oldLength + 1) * (newLength + 1);
  if (oldLength == 0 ||
      newLength == 0 ||
      cells > 65536 ||
      cells > budget.remaining) {
    return fallback;
  }
  budget.remaining -= cells;
  final width = newLength + 1;
  final lcs = Uint16List(cells);
  for (var i = oldLength - 1; i >= 0; i--) {
    for (var j = newLength - 1; j >= 0; j--) {
      final cell = i * width + j;
      final down = lcs[cell + width];
      final right = lcs[cell + 1];
      lcs[cell] = oldRunes[commonPrefix + i] == newRunes[commonPrefix + j]
          ? 1 + lcs[cell + width + 1]
          : down >= right
          ? down
          : right;
    }
  }
  final oldRanges = <MobileGitPatchRange>[];
  final newRanges = <MobileGitPatchRange>[];
  void add(
    List<MobileGitPatchRange> ranges,
    List<int> offsets,
    int from,
    int to,
  ) {
    if (from < to) {
      ranges.add((
        start: offsets[commonPrefix + from],
        end: offsets[commonPrefix + to],
      ));
    }
  }

  var i = 0;
  var j = 0;
  var oldStart = 0;
  var newStart = 0;
  while (i < oldLength && j < newLength) {
    if (oldRunes[commonPrefix + i] == newRunes[commonPrefix + j]) {
      add(oldRanges, oldOffsets, oldStart, i);
      add(newRanges, newOffsets, newStart, j);
      i++;
      j++;
      oldStart = i;
      newStart = j;
    } else if (lcs[(i + 1) * width + j] >= lcs[i * width + j + 1]) {
      i++;
    } else {
      j++;
    }
    if (oldRanges.length + newRanges.length > 128) return fallback;
  }
  add(oldRanges, oldOffsets, oldStart, oldLength);
  add(newRanges, newOffsets, newStart, newLength);
  return (List.unmodifiable(oldRanges), List.unmodifiable(newRanges));
}
