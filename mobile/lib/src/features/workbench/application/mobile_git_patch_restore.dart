import 'dart:convert';

import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_lines.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';

typedef MobileGitRestoredDraft = ({String text, int offset});

/// An exact source block from a strictly parsed single regular-file patch.
class _Block {
  _Block(this.oldStart, this.newStart);
  final int oldStart;
  final int newStart;
  final oldLines = <String>[];
  final newLines = <String>[];

  bool matches(MobileGitPatchLine anchor) {
    final old = anchor.kind == .removed;
    if (!old && anchor.kind != .added) return false;
    final number = old ? anchor.oldLineNumber : anchor.newLineNumber;
    if (number == null) return false;
    final lines = old ? oldLines : newLines;
    final index = number - 1 - (old ? oldStart : newStart);
    if (index < 0 || index >= lines.length) return false;
    return anchor.text == (old ? '-' : '+') + _displayLine(lines[index]);
  }

  bool sameAs(_Block other) =>
      oldStart == other.oldStart &&
      newStart == other.newStart &&
      _sameLines(oldLines, other.oldLines) &&
      _sameLines(newLines, other.newLines);
}

String _displayLine(String line) {
  if (line.endsWith('\n')) {
    line = line.substring(0, line.length - 1);
    if (line.endsWith('\r')) line = line.substring(0, line.length - 1);
  }
  return line;
}

bool _sameLines(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

Never _invalid() => throw const FormatException(
  'This diff cannot be safely restored. Use the regular text editor or refresh the diff.',
);

class _Hunk {
  _Hunk(this.oldStart, this.newStart, this.oldCount, this.newCount);
  final int oldStart, newStart, oldCount, newCount;
  final oldLines = <String>[];
  final newLines = <String>[];
  final blocks = <_Block>[];
}

final _hunkHeader = RegExp(
  r'^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(?:.*)$',
);
final _ordinaryIndex = RegExp(
  r'^index [0-9a-f]{4,64}\.\.[0-9a-f]{4,64} 100(?:644|755)$',
);

/// Never interpret a display projection as a patch. Require a single
/// regular, tracked file, exact unquoted path headers, complete hunk counts
/// and original line endings (including Git's EOF marker).
List<_Hunk> _parse(String patch, String path) {
  if (patch.isEmpty ||
      patch.length > 512 * 1024 ||
      utf8.encode(patch).length > 512 * 1024 ||
      patch.contains('\u0000') ||
      patch.contains('\ufffd') ||
      path.contains('\n') ||
      path.contains('\r') ||
      path.contains('\t') ||
      !patch.endsWith('\n')) {
    _invalid();
  }
  final rows = patch.split('\n')..removeLast();
  if (rows.length < 5 ||
      rows[0] != 'diff --git a/$path b/$path' ||
      !_ordinaryIndex.hasMatch(rows[1]) ||
      (rows[2] != '--- a/$path' && rows[2] != '--- a/$path\t') ||
      (rows[3] != '+++ b/$path' && rows[3] != '+++ b/$path\t')) {
    _invalid();
  }
  final hunks = <_Hunk>[];
  var i = 4;
  while (i < rows.length) {
    final header = _hunkHeader.firstMatch(rows[i++]);
    if (header == null) _invalid();
    int number(int group, {int? fallback}) {
      final value = header.group(group);
      final parsed = value == null ? fallback : int.tryParse(value);
      if (parsed == null || parsed < 0 || parsed > 1024 * 1024) _invalid();
      return parsed;
    }

    final oldCount = number(2, fallback: 1);
    final newCount = number(4, fallback: 1);
    final oldStart = number(1) - (oldCount == 0 ? 0 : 1);
    final newStart = number(3) - (newCount == 0 ? 0 : 1);
    if (oldStart < 0 || newStart < 0 || oldCount + newCount == 0) _invalid();
    final previous = hunks.lastOrNull;
    final oldGap =
        oldStart -
        (previous == null ? 0 : previous.oldStart + previous.oldCount);
    final newGap =
        newStart -
        (previous == null ? 0 : previous.newStart + previous.newCount);
    if (oldGap < 0 || oldGap != newGap) _invalid();
    final hunk = _Hunk(oldStart, newStart, oldCount, newCount);
    _Block? block;
    while (i < rows.length && !rows[i].startsWith('@@ ')) {
      final row = rows[i++];
      if (row.isEmpty) _invalid();
      final marker = row[0];
      if (marker != ' ' && marker != '+' && marker != '-') _invalid();
      var line = '${row.substring(1)}\n';
      if (i < rows.length && rows[i] == r'\ No newline at end of file') {
        i++;
        line = line.substring(0, line.length - 1);
      }
      if (marker == ' ') {
        block = null;
      } else {
        if (block == null) {
          block = _Block(
            oldStart + hunk.oldLines.length,
            newStart + hunk.newLines.length,
          );
          hunk.blocks.add(block);
        }
        if (marker == '-') {
          if (block.newLines.isNotEmpty) _invalid();
          block.oldLines.add(line);
        } else {
          block.newLines.add(line);
        }
      }
      if (marker != '+') hunk.oldLines.add(line);
      if (marker != '-') hunk.newLines.add(line);
      if (hunk.oldLines.length > oldCount || hunk.newLines.length > newCount) {
        _invalid();
      }
    }
    if (hunk.oldLines.length != oldCount ||
        hunk.newLines.length != newCount ||
        hunk.blocks.isEmpty) {
      _invalid();
    }
    for (final side in [hunk.oldLines, hunk.newLines]) {
      if (side
          .take(side.length - (side.isEmpty ? 0 : 1))
          .any((line) => !line.endsWith('\n'))) {
        _invalid();
      }
    }
    if (previous != null &&
        (previous.oldLines.lastOrNull?.endsWith('\n') == false ||
            previous.newLines.lastOrNull?.endsWith('\n') == false)) {
      _invalid();
    }
    hunks.add(hunk);
  }
  if (hunks.isEmpty) _invalid();
  return hunks;
}

/// Binds the user's selected displayed change to the exact complete
/// index-to-worktree patch. The new side must reconstruct the saved file
/// byte-for-byte; normalized/filtered/binary/lossy or partial patches fail
/// closed. No Git/index/disk mutation is performed by this planner.
MobileGitRestorePlan prepareMobileGitRestore({
  required String relativePath,
  required String selectedPatch,
  required String fullPatch,
  required String workingText,
  required MobileGitPatchLine anchor,
}) {
  final parsedSelection = _parse(selectedPatch, relativePath);
  final selected = parsedSelection
      .expand((hunk) => hunk.blocks)
      .where((block) => block.matches(anchor))
      .toList();
  if (selected.length != 1) _invalid();
  final complete = selectedPatch == fullPatch
      ? parsedSelection
      : _parse(fullPatch, relativePath);
  if (complete.length != 1) _invalid();
  final hunk = complete.single;
  if (hunk.oldStart != 0 ||
      hunk.newStart != 0 ||
      hunk.newLines.join() != workingText ||
      utf8.encode(workingText).length > maxMobileWorkspaceTextEditBytes) {
    _invalid();
  }
  final matches = hunk.blocks.where(selected.single.sameAs).toList();
  if (matches.length != 1) _invalid();
  return MobileGitRestorePlan._(workingText, hunk.newLines, matches.single);
}

class MobileGitRestorePlan {
  MobileGitRestorePlan._(this._text, List<String> lines, this._block)
    : _offsets = [0] {
    for (final line in lines) {
      _offsets.add(_offsets.last + line.length);
    }
  }
  final String _text;
  final _Block _block;
  final List<int> _offsets;
  int get removedCount => _block.oldLines.length;
  int get addedCount => _block.newLines.length;
  int get firstWorkingLine => _block.newStart + 1;

  /// Only pure insert/delete and explicitly paired equal-size blocks.
  int get selectableLines =>
      removedCount == 0 || addedCount == 0 || removedCount == addedCount
      ? (removedCount > addedCount ? removedCount : addedCount)
      : 0;

  String? oldLine(int index) =>
      removedCount == 0 ? null : _displayLine(_block.oldLines[index]);
  String? newLine(int index) =>
      addedCount == 0 ? null : _displayLine(_block.newLines[index]);

  MobileGitRestoredDraft restore({int? lineIndex}) {
    if (lineIndex != null && (lineIndex < 0 || lineIndex >= selectableLines)) {
      _invalid();
    }
    final first =
        _block.newStart +
        (lineIndex == null || addedCount == 0 ? 0 : lineIndex);
    final count = lineIndex == null
        ? addedCount
        : addedCount == 0
        ? 0
        : 1;
    final replacement = lineIndex == null
        ? _block.oldLines.join()
        : removedCount == 0
        ? ''
        : _block.oldLines[lineIndex];
    final start = _offsets[first];
    final end = _offsets[first + count];
    // Refuse a partial EOF edit that would join two independent lines.
    if (replacement.isNotEmpty &&
        ((start > 0 && _text.codeUnitAt(start - 1) != 10) ||
            (end < _text.length && !replacement.endsWith('\n')))) {
      _invalid();
    }
    final restored = _text.replaceRange(start, end, replacement);
    if (restored == _text ||
        utf8.encode(restored).length > maxMobileWorkspaceTextEditBytes) {
      _invalid();
    }
    return (text: restored, offset: start);
  }
}
