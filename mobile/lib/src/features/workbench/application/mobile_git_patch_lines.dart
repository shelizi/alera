import 'dart:convert';

enum MobileGitPatchLineKind { header, hunk, added, removed, context }

class const MobileGitPatchLine({
  required final String text,
  required final MobileGitPatchLineKind kind,
  final int? changedStart,
  final int? changedEnd,
  final int? oldLineNumber,
  final int? newLineNumber,
});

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
        final bounds = _changedUnicodeBounds(removed.text, added.text);
        if (bounds == null) continue;
        lines[index + pair] = MobileGitPatchLine(
          text: removed.text,
          kind: removed.kind,
          changedStart: bounds.$1,
          changedEnd: bounds.$2,
          oldLineNumber: removed.oldLineNumber,
          newLineNumber: removed.newLineNumber,
        );
        lines[firstAdded + pair] = MobileGitPatchLine(
          text: added.text,
          kind: added.kind,
          changedStart: bounds.$3,
          changedEnd: bounds.$4,
          oldLineNumber: added.oldLineNumber,
          newLineNumber: added.newLineNumber,
        );
      }
    }
    index = end;
  }
  return lines;
}

/// Indices include the +/- prefix (always one UTF-16 code unit) and never
/// split Unicode surrogate pairs. Each input line has a hard work limit.
(int, int, int, int)? _changedUnicodeBounds(String oldLine, String newLine) {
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
  final oldStart = 1 + String.fromCharCodes(oldRunes.take(commonPrefix)).length;
  final newStart = 1 + String.fromCharCodes(newRunes.take(commonPrefix)).length;
  final oldEnd =
      oldLine.length -
      String.fromCharCodes(oldRunes.skip(oldRunes.length - commonSuffix))
          .length;
  final newEnd =
      newLine.length -
      String.fromCharCodes(newRunes.skip(newRunes.length - commonSuffix))
          .length;
  return (oldStart, oldEnd, newStart, newEnd);
}
