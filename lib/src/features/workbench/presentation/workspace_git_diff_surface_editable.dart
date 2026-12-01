part of 'workspace_git_diff_surface.dart';

final class _EditableWorkingTreeDocument {
  _EditableWorkingTreeDocument({
    required this.relativePath,
    required this.loaded,
  }) : currentText = loaded.displayContent;

  final String relativePath;
  native.WorkspaceEditorTextFile loaded;
  String currentText;
  bool saving = false;
  Object? error;

  bool get dirty => currentText != loaded.displayContent;
}

final class _LiveDiffStats {
  const _LiveDiffStats({required this.added, required this.removed});

  final int added;
  final int removed;
}

final class _EditableDiffLineChanges {
  const _EditableDiffLineChanges({
    required this.oldChangedLines,
    required this.newChangedLines,
  });

  final Set<int> oldChangedLines;
  final Set<int> newChangedLines;
}

/// Keeps horizontal diff scrolling under explicit user control.
///
/// EditableText asks ancestor scrollables to reveal the caret/selection. For
/// the side-by-side diff, that implicit horizontal reveal makes the whole pane
/// jump left/right when selection moves between long and short lines. User
/// wheel/drag/scrollbar input remains enabled; only implicit bring-into-view
/// requests are rejected.
final class _NoImplicitHorizontalScrollPhysics extends ScrollPhysics {
  const _NoImplicitHorizontalScrollPhysics({super.parent});

  @override
  _NoImplicitHorizontalScrollPhysics applyTo(ScrollPhysics? ancestor) {
    return _NoImplicitHorizontalScrollPhysics(parent: buildParent(ancestor));
  }

  @override
  bool get allowImplicitScrolling => false;
}

String _normalizeLiveDiffLine(String line, GitDiffWhitespaceMode mode) {
  return switch (mode) {
    GitDiffWhitespaceMode.normal => line,
    GitDiffWhitespaceMode.ignoreEol => line.replaceFirst(
      RegExp(r'[ \t]+$'),
      '',
    ),
    GitDiffWhitespaceMode.ignoreChanges =>
      line.replaceAll(RegExp(r'[ \t]+'), ' ').replaceFirst(RegExp(r' $'), ''),
    GitDiffWhitespaceMode.ignoreAll => line.replaceAll(RegExp(r'[ \t]+'), ''),
  };
}

int _textLineCount(String text) {
  if (text.isEmpty) return 0;
  var count = 1;
  for (var index = 0; index < text.length; index += 1) {
    if (text.codeUnitAt(index) == 0x0a) count += 1;
  }
  if (text.endsWith('\n')) count -= 1;
  return count;
}

enum _EditableLineDiffKind { equal, deletion, addition }

final class _EditableLineDiffStep {
  const _EditableLineDiffStep({
    required this.kind,
    this.oldIndex,
    this.newIndex,
  });

  final _EditableLineDiffKind kind;
  final int? oldIndex;
  final int? newIndex;
}

final class _EditableDiffSpacer {
  const _EditableDiffSpacer({required this.afterLine, required this.count});

  final int afterLine;
  final int count;
}

final class _EditableDiffAlignment {
  const _EditableDiffAlignment({
    required this.oldChangedLines,
    required this.newChangedLines,
    required this.oldSpacers,
    required this.newSpacers,
    required this.added,
    required this.removed,
    required this.visualLineCount,
  });

  final Set<int> oldChangedLines;
  final Set<int> newChangedLines;
  final List<_EditableDiffSpacer> oldSpacers;
  final List<_EditableDiffSpacer> newSpacers;
  final int added;
  final int removed;
  final int visualLineCount;

  _EditableDiffLineChanges get changes => _EditableDiffLineChanges(
    oldChangedLines: oldChangedLines,
    newChangedLines: newChangedLines,
  );
}

const int _editableDiffMaxMyersDistance = 2048;

// Both panes and character highlights consume the same ordered row model.
// Unrelated replacements can share a visual row without being treated as
// a meaningful character-level match.
typedef _EditableDiffRow = ({
  int? oldIndex,
  int? newIndex,
  bool changed,
  bool paired,
});

final class _EditableDiffInputs {
  const _EditableDiffInputs({
    required this.oldLines,
    required this.newLines,
    required this.rows,
    required this.oldText,
    required this.newText,
    required this.oldRenderedLineCount,
    required this.newRenderedLineCount,
  });

  final List<String> oldLines;
  final List<String> newLines;
  final List<_EditableDiffRow> rows;
  final String oldText;
  final String newText;
  // The native CodeForge rope renders a trailing empty row after a final
  // newline, and an empty document still has one editable visual row. The
  // diff matcher deliberately excludes those rows for source comparison.
  final int oldRenderedLineCount;
  final int newRenderedLineCount;
}

int _editableRenderedLineCount(String text, List<String> normalizedLines) {
  final hasTerminalRow =
      text.isEmpty || text.endsWith('\n') || text.endsWith('\r');
  return normalizedLines.length + (hasTerminalRow ? 1 : 0);
}

/// Parse and align once per editor revision. Both the spacer projection and
/// character highlights consume the same similarity-aligned visual rows.
_EditableDiffInputs _prepareEditableDiff(
  String baseline,
  String current,
  GitDiffWhitespaceMode whitespaceMode,
) {
  final oldLines = _splitFullFileLines(baseline);
  final newLines = _splitFullFileLines(current);
  final normalizedOld = [
    for (final line in oldLines) _normalizeLiveDiffLine(line, whitespaceMode),
  ];
  final normalizedNew = [
    for (final line in newLines) _normalizeLiveDiffLine(line, whitespaceMode),
  ];
  // A large changed block with no common normalized line cannot have
  // unchanged Myers steps. Avoid quadratic frontier/trace allocation; the
  // coarse prefix + deletion + addition + suffix sequence is exact here.
  final steps = _editableDiffHasNoSharedMiddle(normalizedOld, normalizedNew)
      ? _coarseEditableLineDiff(normalizedOld, normalizedNew)
      : ((normalizedOld.length + normalizedNew.length >= 1024
                ? _anchoredEditableLineDiff(normalizedOld, normalizedNew)
                : null) ??
            _myersEditableLineDiff(normalizedOld, normalizedNew) ??
            _anchoredEditableLineDiff(normalizedOld, normalizedNew) ??
            _coarseEditableLineDiff(normalizedOld, normalizedNew));
  return _EditableDiffInputs(
    oldLines: oldLines,
    newLines: newLines,
    rows: _projectEditableDiffRows(oldLines, newLines, steps),
    oldText: baseline,
    newText: current,
    oldRenderedLineCount: _editableRenderedLineCount(baseline, oldLines),
    newRenderedLineCount: _editableRenderedLineCount(current, newLines),
  );
}

// The ordinary read-only split matcher is reused for small runs. Larger
// replacements use a bounded sparse monotonic chain near three diagonals,
// rather than a full quadratic matrix or unconditional positional pairing.
List<(int, int)> _editableReplacementMatches(
  List<String> oldLines,
  List<String> newLines,
) {
  final height = oldLines.length;
  final width = newLines.length;
  if (height == 0 || width == 0) return const [];
  if (height * width <= _maxDiffLineAlignmentCells) {
    return [
      for (final (old, next) in _alignDiffChangedLines(oldLines, newLines))
        if (old != null && next != null) (old, next),
    ];
  }

  const maxCandidates = 8192;
  // Extremely large rewrites remain compact but don't invent fine highlights.
  if (math.max(height, width) > 4096) return const [];
  var budget = maxCandidates;
  final half = math.min(2, math.max(0, maxCandidates ~/ height ~/ 3 - 1) ~/ 2);
  final tree = List<int>.filled(width + 1, -1);
  final nodes = <({int old, int next, int score, int previous})>[];

  int better(int a, int b) {
    if (a < 0) return b;
    if (b < 0) return a;
    return nodes[b].score > nodes[a].score ? b : a;
  }

  int bestBefore(int j) {
    var best = -1;
    for (var k = j; k > 0; k -= k & -k) {
      best = better(best, tree[k]);
    }
    return best;
  }

  for (var i = 0; i < height && budget > 0; i++) {
    final centers = [
      i * width ~/ height,
      math.min(i, width - 1),
      (i + width - height).clamp(0, width - 1),
    ];
    final candidates = <int>{
      for (final center in centers)
        for (
          var j = math.max(0, center - half);
          j <= math.min(width - 1, center + half);
          j++
        )
          j,
    }.toList()..sort();
    final first = nodes.length;
    for (final j in candidates) {
      if (budget == 0) break;
      budget--;
      final score = _diffLineMatchScore(oldLines[i], newLines[j]);
      if (score == 0) continue;
      final previous = bestBefore(j);
      nodes.add((
        old: i,
        next: j,
        score: score + (previous < 0 ? 0 : nodes[previous].score),
        previous: previous,
      ));
    }
    // Publish after the complete old-line batch: one line cannot match twice.
    for (var n = first; n < nodes.length; n++) {
      for (var k = nodes[n].next + 1; k <= width; k += k & -k) {
        tree[k] = better(tree[k], n);
      }
    }
  }

  final matches = <(int, int)>[];
  for (var n = bestBefore(width); n >= 0; n = nodes[n].previous) {
    matches.add((nodes[n].old, nodes[n].next));
  }
  return matches.reversed.toList(growable: false);
}

List<_EditableDiffRow> _projectEditableDiffRows(
  List<String> oldLines,
  List<String> newLines,
  List<_EditableLineDiffStep> steps,
) {
  final rows = <_EditableDiffRow>[];
  final deletions = <int>[];
  final additions = <int>[];

  void flush() {
    if (deletions.isEmpty && additions.isEmpty) return;
    final matches = _editableReplacementMatches(
      [for (final index in deletions) oldLines[index]],
      [for (final index in additions) newLines[index]],
    );
    var old = 0;
    var next = 0;

    // Keep a wholesale rewrite compact. Its unrelated rows receive complete
    // change ranges, not a misleading character diff against another line.
    void appendGap(int oldEnd, int newEnd) {
      while (old < oldEnd || next < newEnd) {
        rows.add((
          oldIndex: old < oldEnd ? deletions[old++] : null,
          newIndex: next < newEnd ? additions[next++] : null,
          changed: true,
          paired: false,
        ));
      }
    }

    for (final (i, j) in matches) {
      appendGap(i, j);
      rows.add((
        oldIndex: deletions[old++],
        newIndex: additions[next++],
        changed: true,
        paired: true,
      ));
    }
    appendGap(deletions.length, additions.length);
    deletions.clear();
    additions.clear();
  }

  for (final step in steps) {
    switch (step.kind) {
      case _EditableLineDiffKind.equal:
        flush();
        rows.add((
          oldIndex: step.oldIndex,
          newIndex: step.newIndex,
          changed: false,
          paired: false,
        ));
      case _EditableLineDiffKind.deletion:
        deletions.add(step.oldIndex!);
      case _EditableLineDiffKind.addition:
        additions.add(step.newIndex!);
    }
  }
  flush();
  return rows;
}

/// Splits large comparisons at unchanged lines unique to each side. The
/// increasing subsequence prevents crossed/moved anchors; each intervening
/// chunk still uses exact Myers matching when feasible. This avoids treating
/// unchanged middle sections as replacements after the Myers distance cap.
List<_EditableLineDiffStep>? _anchoredEditableLineDiff(
  List<String> oldLines,
  List<String> newLines, {
  int depth = 0,
}) {
  final oldPositions = <String, int>{};
  final newPositions = <String, int>{};
  for (var index = 0; index < oldLines.length; index++) {
    oldPositions.update(oldLines[index], (_) => -1, ifAbsent: () => index);
  }
  for (var index = 0; index < newLines.length; index++) {
    newPositions.update(newLines[index], (_) => -1, ifAbsent: () => index);
  }

  final candidates = <(int, int)>[];
  for (var oldIndex = 0; oldIndex < oldLines.length; oldIndex++) {
    final line = oldLines[oldIndex];
    if (oldPositions[line] != oldIndex) continue;
    final newIndex = newPositions[line];
    if (newIndex != null && newIndex >= 0) {
      candidates.add((oldIndex, newIndex));
    }
  }
  if (candidates.isEmpty) {
    // Some large files contain no unique common lines, but still share
    // substantial repeated runs (closing braces, blank lines, separators).
    // Anchor the first and last matching occurrence of each shared value.
    // The LIS below keeps only monotonic pairs; intervening regions are
    // still diffed, so these anchors never claim different text is equal.
    final oldBounds = <String, (int, int)>{};
    final newBounds = <String, (int, int)>{};
    for (var index = 0; index < oldLines.length; index++) {
      oldBounds.update(
        oldLines[index],
        (bounds) => (bounds.$1, index),
        ifAbsent: () => (index, index),
      );
    }
    for (var index = 0; index < newLines.length; index++) {
      newBounds.update(
        newLines[index],
        (bounds) => (bounds.$1, index),
        ifAbsent: () => (index, index),
      );
    }
    for (final entry in oldBounds.entries) {
      final matching = newBounds[entry.key];
      if (matching == null) continue;
      candidates.add((entry.value.$1, matching.$1));
      if (entry.value.$1 != entry.value.$2 && matching.$1 != matching.$2) {
        candidates.add((entry.value.$2, matching.$2));
      }
    }
    candidates.sort((left, right) {
      final oldComparison = left.$1.compareTo(right.$1);
      return oldComparison != 0 ? oldComparison : left.$2.compareTo(right.$2);
    });
  }
  if (candidates.isEmpty) return null;

  // Longest increasing subsequence of new indices, ordered by old index.
  final tails = <int>[];
  final previous = List<int>.filled(candidates.length, -1);
  for (var index = 0; index < candidates.length; index++) {
    final newIndex = candidates[index].$2;
    var low = 0;
    var high = tails.length;
    while (low < high) {
      final middle = (low + high) >> 1;
      if (candidates[tails[middle]].$2 < newIndex) {
        low = middle + 1;
      } else {
        high = middle;
      }
    }
    if (low > 0) previous[index] = tails[low - 1];
    if (low == tails.length) {
      tails.add(index);
    } else {
      tails[low] = index;
    }
  }

  final orderedAnchors = <(int, int)>[];
  var cursor = tails.last;
  while (cursor >= 0) {
    orderedAnchors.add(candidates[cursor]);
    cursor = previous[cursor];
  }

  final steps = <_EditableLineDiffStep>[];
  void appendChunk(int oldStart, int oldEnd, int newStart, int newEnd) {
    if (oldStart == oldEnd && newStart == newEnd) return;
    final oldChunk = oldLines.sublist(oldStart, oldEnd);
    final newChunk = newLines.sublist(newStart, newEnd);
    if (listEquals(oldChunk, newChunk)) {
      for (var index = 0; index < oldChunk.length; index++) {
        steps.add(
          _EditableLineDiffStep(
            kind: _EditableLineDiffKind.equal,
            oldIndex: oldStart + index,
            newIndex: newStart + index,
          ),
        );
      }
      return;
    }
    final noCommonLines = _editableDiffHasNoSharedMiddle(oldChunk, newChunk);
    final tryAnchors = depth >= 8
        ? null
        : () => _anchoredEditableLineDiff(oldChunk, newChunk, depth: depth + 1);
    final preferAnchors = oldChunk.length + newChunk.length >= 1024;
    final localSteps = noCommonLines
        ? _coarseEditableLineDiff(oldChunk, newChunk)
        : ((preferAnchors ? tryAnchors?.call() : null) ??
              _myersEditableLineDiff(oldChunk, newChunk) ??
              (!preferAnchors ? tryAnchors?.call() : null) ??
              _coarseEditableLineDiff(oldChunk, newChunk));
    for (final step in localSteps) {
      steps.add(
        _EditableLineDiffStep(
          kind: step.kind,
          oldIndex: step.oldIndex == null ? null : oldStart + step.oldIndex!,
          newIndex: step.newIndex == null ? null : newStart + step.newIndex!,
        ),
      );
    }
  }

  var oldCursor = 0;
  var newCursor = 0;
  for (final (oldIndex, newIndex) in orderedAnchors.reversed) {
    appendChunk(oldCursor, oldIndex, newCursor, newIndex);
    steps.add(
      _EditableLineDiffStep(
        kind: _EditableLineDiffKind.equal,
        oldIndex: oldIndex,
        newIndex: newIndex,
      ),
    );
    oldCursor = oldIndex + 1;
    newCursor = newIndex + 1;
  }
  appendChunk(oldCursor, oldLines.length, newCursor, newLines.length);
  return steps;
}

/// True only when the changed interiors have no equal normalized line at all.
/// Unlike a heuristic edit-distance cutoff, this cannot discard valid equal
/// line pairs. Common prefix/suffix lines are explicitly excluded.
bool _editableDiffHasNoSharedMiddle(
  List<String> oldLines,
  List<String> newLines,
) {
  if (oldLines.length < 96 || newLines.length < 96) return false;
  var prefix = 0;
  while (prefix < oldLines.length &&
      prefix < newLines.length &&
      oldLines[prefix] == newLines[prefix]) {
    prefix += 1;
  }
  var oldEnd = oldLines.length;
  var newEnd = newLines.length;
  while (oldEnd > prefix &&
      newEnd > prefix &&
      oldLines[oldEnd - 1] == newLines[newEnd - 1]) {
    oldEnd -= 1;
    newEnd -= 1;
  }
  if (oldEnd - prefix < 96 || newEnd - prefix < 96) return false;
  final oldValues = <String>{for (var i = prefix; i < oldEnd; i++) oldLines[i]};
  for (var i = prefix; i < newEnd; i++) {
    if (oldValues.contains(newLines[i])) return false;
  }
  return true;
}

_EditableDiffAlignment _editableDiffAlignment(
  String baseline,
  String current,
  GitDiffWhitespaceMode whitespaceMode,
) => _editableDiffAlignmentFromInputs(
  _prepareEditableDiff(baseline, current, whitespaceMode),
);

_EditableDiffAlignment _editableDiffAlignmentFromInputs(
  _EditableDiffInputs inputs,
) {
  final oldLines = inputs.oldLines;
  final newLines = inputs.newLines;
  final oldChanged = <int>{};
  final newChanged = <int>{};
  final oldSpacers = <_EditableDiffSpacer>[];
  final newSpacers = <_EditableDiffSpacer>[];
  var oldCursor = 0;
  var newCursor = 0;

  void appendSpacer(
    List<_EditableDiffSpacer> spacers,
    int afterLine,
    int count,
  ) {
    if (spacers.isNotEmpty && spacers.last.afterLine == afterLine) {
      final previous = spacers.removeLast();
      count += previous.count;
    }
    spacers.add(_EditableDiffSpacer(afterLine: afterLine, count: count));
  }

  for (final row in inputs.rows) {
    final oldIndex = row.oldIndex;
    final newIndex = row.newIndex;
    if (oldIndex != null) {
      if (row.changed) oldChanged.add(oldIndex);
      oldCursor++;
    } else {
      appendSpacer(oldSpacers, oldCursor - 1, 1);
    }
    if (newIndex != null) {
      if (row.changed) newChanged.add(newIndex);
      newCursor++;
    } else {
      appendSpacer(newSpacers, newCursor - 1, 1);
    }
  }

  var oldVisualCount =
      inputs.oldRenderedLineCount +
      oldSpacers.fold<int>(0, (sum, item) => sum + item.count);
  var newVisualCount =
      inputs.newRenderedLineCount +
      newSpacers.fold<int>(0, (sum, item) => sum + item.count);
  // The source comparison excludes the terminal empty row, but CodeForge's
  // scroll extents include it. Balance the remaining visual row on the pane
  // that lacks a final newline (or represents an empty document).
  if (oldVisualCount > newVisualCount) {
    appendSpacer(
      newSpacers,
      newLines.length - 1,
      oldVisualCount - newVisualCount,
    );
    newVisualCount = oldVisualCount;
  } else if (newVisualCount > oldVisualCount) {
    appendSpacer(
      oldSpacers,
      oldLines.length - 1,
      newVisualCount - oldVisualCount,
    );
    oldVisualCount = newVisualCount;
  }
  return _EditableDiffAlignment(
    oldChangedLines: oldChanged,
    newChangedLines: newChanged,
    oldSpacers: oldSpacers,
    newSpacers: newSpacers,
    added: newChanged.length,
    removed: oldChanged.length,
    visualLineCount: math.max(oldVisualCount, newVisualCount),
  );
}

List<_EditableLineDiffStep>? _myersEditableLineDiff(
  List<String> oldLines,
  List<String> newLines,
) {
  final oldLength = oldLines.length;
  final newLength = newLines.length;
  if (oldLength == 0) {
    return <_EditableLineDiffStep>[
      for (var index = 0; index < newLength; index += 1)
        _EditableLineDiffStep(
          kind: _EditableLineDiffKind.addition,
          newIndex: index,
        ),
    ];
  }
  if (newLength == 0) {
    return <_EditableLineDiffStep>[
      for (var index = 0; index < oldLength; index += 1)
        _EditableLineDiffStep(
          kind: _EditableLineDiffKind.deletion,
          oldIndex: index,
        ),
    ];
  }

  final maxDistance = math.min(
    oldLength + newLength,
    _editableDiffMaxMyersDistance,
  );
  var frontier = <int, int>{1: 0};
  final trace = <Map<int, int>>[];
  for (var distance = 0; distance <= maxDistance; distance += 1) {
    final next = <int, int>{};
    for (var diagonal = -distance; diagonal <= distance; diagonal += 2) {
      final down = frontier[diagonal + 1] ?? -1;
      final right = frontier[diagonal - 1] ?? -1;
      var oldIndex =
          diagonal == -distance || (diagonal != distance && right < down)
          ? math.max(0, down)
          : math.max(0, right + 1);
      var newIndex = oldIndex - diagonal;
      while (oldIndex < oldLength &&
          newIndex < newLength &&
          oldLines[oldIndex] == newLines[newIndex]) {
        oldIndex += 1;
        newIndex += 1;
      }
      next[diagonal] = oldIndex;
      if (oldIndex >= oldLength && newIndex >= newLength) {
        trace.add(next);
        return _backtrackEditableLineDiff(trace, oldLength, newLength);
      }
    }
    trace.add(next);
    frontier = next;
  }
  return null;
}

List<_EditableLineDiffStep> _backtrackEditableLineDiff(
  List<Map<int, int>> trace,
  int oldLength,
  int newLength,
) {
  final reversed = <_EditableLineDiffStep>[];
  var oldIndex = oldLength;
  var newIndex = newLength;
  for (var distance = trace.length - 1; distance > 0; distance -= 1) {
    final previous = trace[distance - 1];
    final diagonal = oldIndex - newIndex;
    final down = previous[diagonal + 1] ?? -1;
    final right = previous[diagonal - 1] ?? -1;
    final previousDiagonal =
        diagonal == -distance || (diagonal != distance && right < down)
        ? diagonal + 1
        : diagonal - 1;
    final previousOld = previous[previousDiagonal] ?? 0;
    final previousNew = previousOld - previousDiagonal;

    while (oldIndex > previousOld && newIndex > previousNew) {
      oldIndex -= 1;
      newIndex -= 1;
      reversed.add(
        _EditableLineDiffStep(
          kind: _EditableLineDiffKind.equal,
          oldIndex: oldIndex,
          newIndex: newIndex,
        ),
      );
    }
    if (oldIndex == previousOld) {
      newIndex -= 1;
      reversed.add(
        _EditableLineDiffStep(
          kind: _EditableLineDiffKind.addition,
          newIndex: newIndex,
        ),
      );
    } else {
      oldIndex -= 1;
      reversed.add(
        _EditableLineDiffStep(
          kind: _EditableLineDiffKind.deletion,
          oldIndex: oldIndex,
        ),
      );
    }
  }
  while (oldIndex > 0 && newIndex > 0) {
    oldIndex -= 1;
    newIndex -= 1;
    reversed.add(
      _EditableLineDiffStep(
        kind: _EditableLineDiffKind.equal,
        oldIndex: oldIndex,
        newIndex: newIndex,
      ),
    );
  }
  while (oldIndex > 0) {
    oldIndex -= 1;
    reversed.add(
      _EditableLineDiffStep(
        kind: _EditableLineDiffKind.deletion,
        oldIndex: oldIndex,
      ),
    );
  }
  while (newIndex > 0) {
    newIndex -= 1;
    reversed.add(
      _EditableLineDiffStep(
        kind: _EditableLineDiffKind.addition,
        newIndex: newIndex,
      ),
    );
  }
  return reversed.reversed.toList(growable: false);
}

List<_EditableLineDiffStep> _coarseEditableLineDiff(
  List<String> oldLines,
  List<String> newLines,
) {
  var prefix = 0;
  while (prefix < oldLines.length &&
      prefix < newLines.length &&
      oldLines[prefix] == newLines[prefix]) {
    prefix += 1;
  }
  var oldSuffix = oldLines.length;
  var newSuffix = newLines.length;
  while (oldSuffix > prefix &&
      newSuffix > prefix &&
      oldLines[oldSuffix - 1] == newLines[newSuffix - 1]) {
    oldSuffix -= 1;
    newSuffix -= 1;
  }
  return <_EditableLineDiffStep>[
    for (var index = 0; index < prefix; index += 1)
      _EditableLineDiffStep(
        kind: _EditableLineDiffKind.equal,
        oldIndex: index,
        newIndex: index,
      ),
    for (var index = prefix; index < oldSuffix; index += 1)
      _EditableLineDiffStep(
        kind: _EditableLineDiffKind.deletion,
        oldIndex: index,
      ),
    for (var index = prefix; index < newSuffix; index += 1)
      _EditableLineDiffStep(
        kind: _EditableLineDiffKind.addition,
        newIndex: index,
      ),
    for (var offset = 0; offset < oldLines.length - oldSuffix; offset += 1)
      _EditableLineDiffStep(
        kind: _EditableLineDiffKind.equal,
        oldIndex: oldSuffix + offset,
        newIndex: newSuffix + offset,
      ),
  ];
}

List<(int, int)> _editableChangedLineRanges(Set<int> lines) {
  if (lines.isEmpty) return const <(int, int)>[];
  final sorted = lines.toList(growable: false)..sort();
  final result = <(int, int)>[];
  var start = sorted.first;
  var end = start;
  for (final line in sorted.skip(1)) {
    if (line == end + 1) {
      end = line;
      continue;
    }
    result.add((start, end));
    start = line;
    end = line;
  }
  result.add((start, end));
  return result;
}

({List<_IntralineRange> left, List<_IntralineRange> right})
_editableIntralineRangesFromInputs(_EditableDiffInputs inputs) {
  final oldLines = inputs.oldLines;
  final newLines = inputs.newLines;
  final oldOffsets = _editableDiffLineOffsets(inputs.oldText, oldLines.length);
  final newOffsets = _editableDiffLineOffsets(inputs.newText, newLines.length);
  final left = <_IntralineRange>[];
  final right = <_IntralineRange>[];

  void appendRanges(
    List<_IntralineRange> target,
    List<_IntralineRange> ranges,
    int offset,
  ) {
    for (final range in ranges) {
      target.add(_IntralineRange(offset + range.start, offset + range.end));
    }
  }

  for (final row in inputs.rows) {
    if (!row.changed) continue;
    final oldIndex = row.oldIndex;
    final newIndex = row.newIndex;
    if (row.paired && oldIndex != null && newIndex != null) {
      final pair = _intralineDiff(oldLines[oldIndex], newLines[newIndex]);
      appendRanges(left, pair.left, oldOffsets[oldIndex]);
      appendRanges(right, pair.right, newOffsets[newIndex]);
    } else {
      if (oldIndex != null) {
        appendRanges(
          left,
          _fullIntralineRange(oldLines[oldIndex]),
          oldOffsets[oldIndex],
        );
      }
      if (newIndex != null) {
        appendRanges(
          right,
          _fullIntralineRange(newLines[newIndex]),
          newOffsets[newIndex],
        );
      }
    }
  }
  return (left: left, right: right);
}

// Line comparison normalizes line endings, but highlight coordinates must
// refer to the original displayed text (including both units of CRLF).
List<int> _editableDiffLineOffsets(String text, int lineCount) {
  if (lineCount == 0) return const [];
  final offsets = <int>[0];
  for (var i = 0; i < text.length && offsets.length < lineCount; i++) {
    final unit = text.codeUnitAt(i);
    if (unit == 0x0d) {
      if (i + 1 < text.length && text.codeUnitAt(i + 1) == 0x0a) i++;
      offsets.add(i + 1);
    } else if (unit == 0x0a) {
      offsets.add(i + 1);
    }
  }
  return offsets;
}

// Flutter's TextSpan expects UTF-16 indices, whereas CodeForge's Rope and
// SearchHighlight use Unicode scalar indices. Translate sorted ranges in a
// single scan of supplementary characters, rather than rescanning the
// document for each match.
final _diffSupplementaryCharacters = RegExp(r'[\uD800-\uDBFF][\uDC00-\uDFFF]');

List<_IntralineRange> _codeForgeDiffHighlightRanges(
  String text,
  List<_IntralineRange> ranges,
) {
  if (ranges.isEmpty) return ranges;
  final pairs = _diffSupplementaryCharacters.allMatches(text).iterator;
  var hasPair = pairs.moveNext();
  if (!hasPair || pairs.current.end > ranges.last.end) return ranges;
  var adjustment = 0;

  int scalarOffset(int utf16Offset) {
    while (hasPair && pairs.current.end <= utf16Offset) {
      adjustment++;
      hasPair = pairs.moveNext();
    }
    return utf16Offset - adjustment;
  }

  return [
    for (final range in ranges)
      _IntralineRange(scalarOffset(range.start), scalarOffset(range.end)),
  ];
}

final class _EditableDiffSnapshot {
  const _EditableDiffSnapshot({
    required this.alignment,
    required this.ranges,
    required this.oldText,
    required this.newText,
  });

  final _EditableDiffAlignment alignment;
  final ({List<_IntralineRange> left, List<_IntralineRange> right}) ranges;
  final String oldText;
  final String newText;
}

_EditableDiffSnapshot _computeEditableDiffSnapshot(
  String baseline,
  String current,
  GitDiffWhitespaceMode whitespaceMode,
) {
  final inputs = _prepareEditableDiff(baseline, current, whitespaceMode);
  return _EditableDiffSnapshot(
    alignment: _editableDiffAlignmentFromInputs(inputs),
    ranges: _editableIntralineRangesFromInputs(inputs),
    oldText: baseline,
    newText: current,
  );
}

@visibleForTesting
({
  List<({int afterLine, int count})> oldSpacers,
  List<({int afterLine, int count})> newSpacers,
  List<({int start, int end})> oldHighlights,
  List<({int start, int end})> newHighlights,
  int added,
  int removed,
  int visualLineCount,
})
workspaceEditableDiffSnapshotForTesting({
  required String baseline,
  required String current,
  GitDiffWhitespaceMode whitespaceMode = GitDiffWhitespaceMode.normal,
}) {
  final snapshot = _computeEditableDiffSnapshot(
    baseline,
    current,
    whitespaceMode,
  );
  return (
    oldSpacers: [
      for (final spacer in snapshot.alignment.oldSpacers)
        (afterLine: spacer.afterLine, count: spacer.count),
    ],
    newSpacers: [
      for (final spacer in snapshot.alignment.newSpacers)
        (afterLine: spacer.afterLine, count: spacer.count),
    ],
    oldHighlights: [
      for (final range in snapshot.ranges.left)
        (start: range.start, end: range.end),
    ],
    newHighlights: [
      for (final range in snapshot.ranges.right)
        (start: range.start, end: range.end),
    ],
    added: snapshot.alignment.added,
    removed: snapshot.alignment.removed,
    visualLineCount: snapshot.alignment.visualLineCount,
  );
}

@visibleForTesting
({
  List<({int start, int end})> oldHighlights,
  List<({int start, int end})> newHighlights,
})
workspaceEditableDiffNativeHighlightsForTesting({
  required String baseline,
  required String current,
}) {
  final snapshot = _computeEditableDiffSnapshot(
    baseline,
    current,
    GitDiffWhitespaceMode.normal,
  );
  return (
    oldHighlights: [
      for (final range in _codeForgeDiffHighlightRanges(
        baseline,
        snapshot.ranges.left,
      ))
        (start: range.start, end: range.end),
    ],
    newHighlights: [
      for (final range in _codeForgeDiffHighlightRanges(
        current,
        snapshot.ranges.right,
      ))
        (start: range.start, end: range.end),
    ],
  );
}

/// Cache a projection while Flutter echoes one editor revision through both
/// controller listeners and didUpdateWidget. No duplicate Myers pass.
final class _EditableDiffMemo {
  String? _baseline;
  String? _current;
  GitDiffWhitespaceMode? _mode;
  _EditableDiffSnapshot? _last;

  _EditableDiffSnapshot resolve(
    String baseline,
    String current,
    GitDiffWhitespaceMode mode,
  ) {
    final existing = _last;
    if (existing != null &&
        _baseline == baseline &&
        _current == current &&
        _mode == mode) {
      return existing;
    }
    final result = _computeEditableDiffSnapshot(baseline, current, mode);
    _baseline = baseline;
    _current = current;
    _mode = mode;
    _last = result;
    return result;
  }
}

@visibleForTesting
({bool reused, bool invalidatedOnText, bool invalidatedOnMode})
workspaceEditableDiffMemoForTesting() {
  final memo = _EditableDiffMemo();
  final initial = memo.resolve(
    'before\n',
    'after\n',
    GitDiffWhitespaceMode.normal,
  );
  final repeated = memo.resolve(
    'before\n',
    'after\n',
    GitDiffWhitespaceMode.normal,
  );
  final changed = memo.resolve(
    'before\n',
    'other\n',
    GitDiffWhitespaceMode.normal,
  );
  final modeChanged = memo.resolve(
    'before\n',
    'other\n',
    GitDiffWhitespaceMode.ignoreAll,
  );
  return (
    reused: identical(initial, repeated),
    invalidatedOnText: !identical(initial, changed),
    invalidatedOnMode: !identical(changed, modeChanged),
  );
}

List<({int afterLine, String content})> _editableSpacerRanges(
  List<_EditableDiffSpacer> spacers,
) => <({int afterLine, String content})>[
  for (final spacer in spacers)
    (
      afterLine: spacer.afterLine,
      content: List<String>.filled(spacer.count, '').join('\n'),
    ),
];

@visibleForTesting
({
  List<({int afterLine, int count})> oldSpacers,
  List<({int afterLine, int count})> newSpacers,
  int added,
  int removed,
  int visualLineCount,
})
workspaceEditableDiffAlignmentForTesting({
  required String baseline,
  required String current,
  GitDiffWhitespaceMode whitespaceMode = GitDiffWhitespaceMode.normal,
}) {
  final alignment = _editableDiffAlignment(baseline, current, whitespaceMode);
  return (
    oldSpacers: <({int afterLine, int count})>[
      for (final spacer in alignment.oldSpacers)
        (afterLine: spacer.afterLine, count: spacer.count),
    ],
    newSpacers: <({int afterLine, int count})>[
      for (final spacer in alignment.newSpacers)
        (afterLine: spacer.afterLine, count: spacer.count),
    ],
    added: alignment.added,
    removed: alignment.removed,
    visualLineCount: alignment.visualLineCount,
  );
}

String _widestDiffLineCandidate(String text) {
  if (text.isEmpty) return ' ';
  var bestStart = 0;
  var bestEnd = 0;
  var bestColumns = -1;
  var lineStart = 0;
  var columns = 0;

  void finishLine(int end) {
    if (columns > bestColumns) {
      bestColumns = columns;
      bestStart = lineStart;
      bestEnd = end;
    }
  }

  for (var index = 0; index < text.length; index += 1) {
    final unit = text.codeUnitAt(index);
    if (unit == 0x0a || unit == 0x0d) {
      finishLine(index);
      if (unit == 0x0d &&
          index + 1 < text.length &&
          text.codeUnitAt(index + 1) == 0x0a) {
        index += 1;
      }
      lineStart = index + 1;
      columns = 0;
      continue;
    }
    columns += switch (unit) {
      0x09 => 4,
      <= 0x7f => 1,
      _ => 2,
    };
  }
  finishLine(text.length);
  if (bestEnd <= bestStart) return ' ';
  return text.substring(bestStart, bestEnd);
}

extension _WorkspaceGitDiffEditable on _WorkspaceGitDiffSurfaceState {
  bool _canEditWorkingTreeFile(GitDiffFile file) {
    return widget.tab.gitDiffSource == WorkspaceGitDiffSource.workingTree &&
        file.area != GitChangeArea.staged &&
        (file.area == GitChangeArea.unstaged ||
            file.area == GitChangeArea.untracked) &&
        file.status != GitChangeStatus.deleted &&
        !file.isBinary &&
        !file.isLarge &&
        !file.isGitlink;
  }

  Future<void> _ensureEditableDocument({
    required GitDiffFile file,
    required WorkspaceSourceControlScope sourceControlScope,
    required int loadGeneration,
  }) async {
    if (!_canEditWorkingTreeFile(file)) return;
    final relativePath = sourceControlScope.toWorkspaceRelativePath(file.path);
    if (relativePath == null || _editableDocuments.containsKey(file.path)) {
      return;
    }
    try {
      final tabSize = ref
          .read(settingsControllerProvider)
          .editor
          .tabSize
          .clamp(1, 8)
          .toInt();
      final loaded = await ref
          .read(workspaceFileServiceProvider)
          .readEditorTextFile(
            workspacePath: widget.workspace.path,
            relativePath: relativePath,
            tabSize: tabSize,
            encoding: _encodingSelection.encoding,
          );
      if (!mounted || loadGeneration != _diffLoadGeneration) return;
      _updateDiffState(() {
        _editableDocuments[file.path] = _EditableWorkingTreeDocument(
          relativePath: relativePath,
          loaded: loaded,
        );
      });
    } catch (_) {
      // The ordinary read-only diff remains available when the workspace file
      // cannot be opened through the editor pipeline.
    }
  }

  void _editWorkingTreeDocument(GitDiffFile file, String text) {
    final document = _editableDocuments[file.path];
    if (document == null || document.currentText == text) return;
    // The editable diff owns the TextField and already rebuilds itself on
    // input. Mutating the document here is enough for save/dirty state; a
    // parent surface setState would rebuild the entire diff tree for every
    // keystroke and is especially expensive for full-file side-by-side views.
    document.currentText = text;
    document.error = null;
  }

  Future<void> _saveWorkingTreeDocument(GitDiffFile file) async {
    final document = _editableDocuments[file.path];
    if (document == null || document.saving || !document.dirty) return;
    _updateDiffState(() {
      document.saving = true;
      document.error = null;
    });
    final contentBeingSaved = document.currentText;
    try {
      final saved = await _writeWorkingTreeDocument(
        document,
        overwriteIfChanged: false,
      );
      if (!mounted) return;
      final unchanged = _acceptWorkingTreeSave(
        document,
        saved,
        contentBeingSaved: contentBeingSaved,
      );
      if (unchanged) {
        _load();
      }
    } catch (error) {
      if (!mounted) return;
      if (error is native.WorkspaceFileError &&
          error.kind == native.WorkspaceFileErrorKind.conflict) {
        final overwrite = await showDialog<bool>(
          context: context,
          builder: (context) => const AleraConfirmDialog(
            title: 'File changed on disk',
            message: 'Overwrite the file with the diff editor contents?',
            confirmLabel: 'Overwrite',
            destructive: true,
          ),
        );
        if (overwrite == true && mounted) {
          final overwriteContent = document.currentText;
          try {
            final saved = await _writeWorkingTreeDocument(
              document,
              overwriteIfChanged: true,
            );
            if (!mounted) return;
            final unchanged = _acceptWorkingTreeSave(
              document,
              saved,
              contentBeingSaved: overwriteContent,
            );
            if (unchanged) {
              _load();
            }
          } catch (overwriteError) {
            if (mounted) {
              _updateDiffState(() => document.error = overwriteError);
            }
          }
        }
      } else {
        _updateDiffState(() => document.error = error);
      }
    } finally {
      if (mounted && identical(_editableDocuments[file.path], document)) {
        _updateDiffState(() => document.saving = false);
      }
    }
  }

  Future<native.WorkspaceEditorTextFile> _writeWorkingTreeDocument(
    _EditableWorkingTreeDocument document, {
    required bool overwriteIfChanged,
  }) {
    final tabSize = ref
        .read(settingsControllerProvider)
        .editor
        .tabSize
        .clamp(1, 8)
        .toInt();
    return ref
        .read(workspaceFileServiceProvider)
        .writeEditorTextFile(
          workspacePath: widget.workspace.path,
          relativePath: document.relativePath,
          currentDisplayContent: document.currentText,
          originalRawContent: document.loaded.rawContent,
          originalDisplayContent: document.loaded.displayContent,
          expectedContentToken: document.loaded.contentToken,
          overwriteIfChanged: overwriteIfChanged,
          tabSize: tabSize,
          encoding: document.loaded.encoding,
        );
  }

  bool _acceptWorkingTreeSave(
    _EditableWorkingTreeDocument document,
    native.WorkspaceEditorTextFile saved, {
    required String contentBeingSaved,
  }) {
    final unchanged = document.currentText == contentBeingSaved;
    document.loaded = saved;
    if (unchanged) {
      document.currentText = saved.displayContent;
    }
    document.error = null;
    return unchanged;
  }
}

/// About half a second at 60 Hz, matching the editor tab's restore window.
const int _editableDiffScrollRestoreAttempts = 30;

class _EditableWorkingTreeDiff extends StatefulWidget {
  const _EditableWorkingTreeDiff({
    super.key,
    required this.file,
    required this.syntax,
    required this.navigation,
    required this.baseline,
    required this.document,
    required this.whitespaceMode,
    this.viewportHeight,
    required this.onChanged,
    required this.onSave,
    this.scrollStorageKey,
  });

  final GitDiffFile file;
  final _DiffSyntaxStyle syntax;
  final _DiffChangeNavigator navigation;
  final String baseline;
  final _EditableWorkingTreeDocument document;
  final GitDiffWhitespaceMode whitespaceMode;
  final double? viewportHeight;
  final ValueChanged<String> onChanged;
  final VoidCallback onSave;

  /// Where this file's pane offsets live in the route's [PageStorage]. The
  /// panes are CodeForge editors with their own controllers, so they are saved
  /// and restored explicitly rather than through a [PageStorageKey].
  final String? scrollStorageKey;

  @override
  State<_EditableWorkingTreeDiff> createState() =>
      _EditableWorkingTreeDiffState();
}

class _DiffOverviewRuler extends StatelessWidget {
  const _DiffOverviewRuler({
    super.key,
    required this.changes,
    required this.lineCount,
    required this.scrollController,
  });

  static const double width = 14;

  final _EditableDiffLineChanges changes;
  final int lineCount;
  final ScrollController scrollController;

  void _jumpTo(double localY, double height) {
    if (!scrollController.hasClients || height <= 0) return;
    final position = scrollController.position;
    final ratio = (localY / height).clamp(0.0, 1.0);
    final target = (ratio * position.maxScrollExtent).clamp(
      position.minScrollExtent,
      position.maxScrollExtent,
    );
    scrollController.jumpTo(target);
  }

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: context.tr('Diff Overview'),
      child: Semantics(
        button: true,
        label: context.tr(
          'Diff overview, ${changes.oldChangedLines.length} removed, '
          '${changes.newChangedLines.length} added',
        ),
        child: DecoratedBox(
          decoration: const BoxDecoration(
            color: AleraTokens.surfaceVariant,
            border: Border(left: BorderSide(color: AleraTokens.borderSubtle)),
          ),
          child: LayoutBuilder(
            builder: (context, constraints) {
              final height = constraints.maxHeight;
              return MouseRegion(
                cursor: SystemMouseCursors.click,
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTapDown: (details) =>
                      _jumpTo(details.localPosition.dy, height),
                  onVerticalDragStart: (details) =>
                      _jumpTo(details.localPosition.dy, height),
                  onVerticalDragUpdate: (details) =>
                      _jumpTo(details.localPosition.dy, height),
                  child: SizedBox(
                    width: width,
                    child: AnimatedBuilder(
                      animation: scrollController,
                      builder: (context, _) {
                        var viewportStart = 0.0;
                        var viewportEnd = 1.0;
                        if (scrollController.hasClients &&
                            scrollController.position.hasContentDimensions) {
                          final position = scrollController.position;
                          final totalExtent =
                              position.maxScrollExtent +
                              position.viewportDimension;
                          if (totalExtent > 0) {
                            viewportStart = (position.pixels / totalExtent)
                                .clamp(0.0, 1.0);
                            viewportEnd =
                                ((position.pixels +
                                            position.viewportDimension) /
                                        totalExtent)
                                    .clamp(viewportStart, 1.0);
                          }
                        }
                        return CustomPaint(
                          painter: _DiffOverviewPainter(
                            oldChangedLines: changes.oldChangedLines,
                            newChangedLines: changes.newChangedLines,
                            lineCount: lineCount,
                            viewportStart: viewportStart,
                            viewportEnd: viewportEnd,
                          ),
                        );
                      },
                    ),
                  ),
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}

class _DiffOverviewPainter extends CustomPainter {
  const _DiffOverviewPainter({
    required this.oldChangedLines,
    required this.newChangedLines,
    required this.lineCount,
    required this.viewportStart,
    required this.viewportEnd,
  });

  final Set<int> oldChangedLines;
  final Set<int> newChangedLines;
  final int lineCount;
  final double viewportStart;
  final double viewportEnd;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0 || size.height <= 0) return;

    final contentWidth = math.max(0.0, size.width - 4);
    final halfWidth = contentWidth / 2;
    final markerHeight = math.max(
      2.0,
      math.min(5.0, size.height / math.max(lineCount, 1) * 1.5),
    );
    final denominator = math.max(lineCount - 1, 1);

    double markerTop(int lineIndex) {
      final ratio = (lineIndex / denominator).clamp(0.0, 1.0);
      return ratio * math.max(0.0, size.height - markerHeight);
    }

    final removedPaint = Paint()..color = AleraTokens.error;
    final addedPaint = Paint()..color = AleraTokens.success;
    for (final lineIndex in oldChangedLines) {
      canvas.drawRect(
        Rect.fromLTWH(2, markerTop(lineIndex), halfWidth, markerHeight),
        removedPaint,
      );
    }
    for (final lineIndex in newChangedLines) {
      canvas.drawRect(
        Rect.fromLTWH(
          2 + halfWidth,
          markerTop(lineIndex),
          halfWidth,
          markerHeight,
        ),
        addedPaint,
      );
    }

    final top = viewportStart.clamp(0.0, 1.0) * size.height;
    final bottom = viewportEnd.clamp(viewportStart, 1.0) * size.height;
    final viewportRect = Rect.fromLTRB(
      1,
      top,
      size.width - 1,
      math.max(top + 4, bottom).clamp(0.0, size.height),
    );
    canvas.drawRect(
      viewportRect,
      Paint()..color = AleraTokens.foregroundMuted.withValues(alpha: 0.08),
    );
    canvas.drawRect(
      viewportRect,
      Paint()
        ..color = AleraTokens.foregroundMuted.withValues(alpha: 0.5)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1,
    );
  }

  @override
  bool shouldRepaint(covariant _DiffOverviewPainter oldDelegate) =>
      oldDelegate.oldChangedLines != oldChangedLines ||
      oldDelegate.newChangedLines != newChangedLines ||
      oldDelegate.lineCount != lineCount ||
      oldDelegate.viewportStart != viewportStart ||
      oldDelegate.viewportEnd != viewportEnd;
}

class _EditableWorkingTreeDiffState extends State<_EditableWorkingTreeDiff> {
  code_forge.CodeForgeController? _leftController;
  code_forge.CodeForgeController? _controller;
  code_forge.UndoRedoController? _leftUndoController;
  code_forge.UndoRedoController? _undoController;
  late final _DiffSyntaxTextEditingController _leftFallbackController;
  late final _DiffSyntaxTextEditingController _fallbackController;
  late final FocusNode _leftFocusNode;
  late final FocusNode _rightFocusNode;
  late final ScrollController _leftHorizontalController;
  late final ScrollController _rightHorizontalController;
  late final ScrollController _leftVerticalController;
  late final ScrollController _rightVerticalController;
  final _EditableDiffMemo _diffMemo = _EditableDiffMemo();
  late _EditableDiffSnapshot _diffSnapshot;
  _EditableDiffAlignment get _alignment => _diffSnapshot.alignment;
  var _syncingHorizontal = false;
  var _syncingVertical = false;
  var _syncingControllerText = false;
  var _restoredScroll = false;

  @override
  void initState() {
    super.initState();
    _leftFallbackController = _DiffSyntaxTextEditingController(
      text: widget.baseline,
      syntax: widget.syntax,
      highlightBackground: _diffIntralineHighlightColor(
        GitDiffLineKind.deletion,
      ),
    );
    _fallbackController = _DiffSyntaxTextEditingController(
      text: widget.document.currentText,
      syntax: widget.syntax,
      highlightBackground: _diffIntralineHighlightColor(
        GitDiffLineKind.addition,
      ),
    );
    try {
      _leftController = code_forge.CodeForgeController()
        ..text = widget.baseline;
      _controller = code_forge.CodeForgeController()
        ..text = widget.document.currentText;
      _leftUndoController = code_forge.UndoRedoController();
      _undoController = code_forge.UndoRedoController();
    } on StateError {
      _leftController = null;
      _controller = null;
      _leftUndoController = null;
      _undoController = null;
    }
    _leftFocusNode = FocusNode();
    _rightFocusNode = FocusNode();
    _leftHorizontalController = ScrollController(keepScrollOffset: false);
    _rightHorizontalController = ScrollController(keepScrollOffset: false);
    _leftVerticalController = ScrollController();
    _rightVerticalController = ScrollController();
    _diffSnapshot = _diffMemo.resolve(
      widget.baseline,
      widget.document.currentText,
      widget.whitespaceMode,
    );
    _controller?.addListener(_handleEditableControllerChanged);
    _leftHorizontalController.addListener(_syncHorizontalFromLeft);
    _rightHorizontalController.addListener(_syncHorizontalFromRight);
    _leftVerticalController.addListener(_syncVerticalFromLeft);
    _rightVerticalController.addListener(_syncVerticalFromRight);
    _applyAlignmentDecorations();
    widget.navigation.addListener(_navigateToSelectedChange);
    _navigateToSelectedChange();
  }

  void _navigateToSelectedChange() {
    final target = widget.navigation.target;
    if (target == null ||
        target.editablePath != widget.file.path ||
        target.editableLine == null) {
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final line = target.editableLine!;
      if (_usesCodeForge) {
        // Hunk headers locate lines on the new/editable side. Their raw line
        // numbers may differ on the original side after insertions/deletions.
        // Drive only the editable pane and let existing Y synchronization
        // position the original, avoiding two competing scroll animations.
        final editor = _controller!;
        editor.scrollToLine(line.clamp(0, editor.lineCount - 1));
      } else {
        for (final controller in <ScrollController>[
          _leftVerticalController,
          _rightVerticalController,
        ]) {
          if (!controller.hasClients) continue;
          final position = controller.position;
          controller.jumpTo(
            (line * 18.0).clamp(
              position.minScrollExtent,
              position.maxScrollExtent,
            ),
          );
        }
      }
    });
  }

  @override
  void didUpdateWidget(covariant _EditableWorkingTreeDiff oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.navigation != widget.navigation) {
      oldWidget.navigation.removeListener(_navigateToSelectedChange);
      widget.navigation.addListener(_navigateToSelectedChange);
      _navigateToSelectedChange();
    }
    if (!identical(oldWidget.syntax, widget.syntax)) {
      _leftFallbackController.updateSyntax(widget.syntax);
      _fallbackController.updateSyntax(widget.syntax);
    }
    if (oldWidget.baseline != widget.baseline &&
        _leftDisplayedText != widget.baseline) {
      _replaceDisplayedText(isLeft: true, text: widget.baseline);
    }
    if (_editableDisplayedText != widget.document.currentText &&
        oldWidget.document.currentText != widget.document.currentText) {
      _replaceDisplayedText(isLeft: false, text: widget.document.currentText);
    }
    if (oldWidget.baseline != widget.baseline ||
        oldWidget.document.currentText != widget.document.currentText ||
        oldWidget.whitespaceMode != widget.whitespaceMode) {
      _refreshAlignment(notify: false);
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_restoredScroll) return;
    _restoredScroll = true;
    final key = widget.scrollStorageKey;
    final saved = key == null
        ? null
        : PageStorage.maybeOf(context)?.readState(context, identifier: key);
    if (saved is List<double?>) {
      _scheduleScrollRestore(saved, attempt: 0);
    }
  }

  @override
  void deactivate() {
    // Before children unmount: dispose() would find the panes detached.
    final key = widget.scrollStorageKey;
    if (key != null) {
      PageStorage.maybeOf(context)?.writeState(context, <double?>[
        for (var i = 0; i < _paneControllers.length; i++)
          i < 2 && _paneControllers[i].hasClients
              ? _paneControllers[i].offset
              : null,
      ], identifier: key);
    }
    super.deactivate();
  }

  List<ScrollController> get _paneControllers => <ScrollController>[
    _leftVerticalController,
    _rightVerticalController,
    _leftHorizontalController,
    _rightHorizontalController,
  ];

  void _scheduleScrollRestore(List<double?> offsets, {required int attempt}) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      var done = true;
      final controllers = _paneControllers;
      for (var i = 0; i < controllers.length && i < offsets.length; i++) {
        if (i >= 2) continue; // A different file always starts at x = 0.
        final offset = offsets[i];
        final controller = controllers[i];
        if (offset == null) continue;
        if (!controller.hasClients ||
            !controller.position.hasContentDimensions) {
          done = false;
          continue;
        }
        final position = controller.position;
        final target = offset
            .clamp(position.minScrollExtent, position.maxScrollExtent)
            .toDouble();
        if (position.pixels != target) controller.jumpTo(target);
        if (target != offset) done = false;
      }
      // The editors lay a long file out over several frames; until then the
      // extent is short and the offset would be clamped short.
      if (!done && attempt < _editableDiffScrollRestoreAttempts) {
        _scheduleScrollRestore(offsets, attempt: attempt + 1);
        WidgetsBinding.instance.scheduleFrame();
      }
    });
  }

  @override
  void dispose() {
    widget.navigation.removeListener(_navigateToSelectedChange);
    _controller?.removeListener(_handleEditableControllerChanged);
    _leftHorizontalController.dispose();
    _rightHorizontalController.dispose();
    _leftVerticalController.dispose();
    _rightVerticalController.dispose();
    _leftFocusNode.dispose();
    _rightFocusNode.dispose();
    _leftUndoController?.dispose();
    _undoController?.dispose();
    _leftController?.dispose();
    _controller?.dispose();
    _leftFallbackController.dispose();
    _fallbackController.dispose();
    super.dispose();
  }

  bool get _usesCodeForge => _controller != null && _leftController != null;
  String get _leftDisplayedText =>
      _leftController?.text ?? _leftFallbackController.text;
  String get _editableDisplayedText =>
      _controller?.text ?? _fallbackController.text;

  void _replaceDisplayedText({required bool isLeft, required String text}) {
    _syncingControllerText = true;
    try {
      if (isLeft) {
        final controller = _leftController;
        if (controller != null) {
          controller.text = text;
        }
        if (_leftFallbackController.text != text) {
          _leftFallbackController.text = text;
        }
      } else {
        final controller = _controller;
        if (controller != null) {
          controller.text = text;
        }
        if (_fallbackController.text != text) {
          _fallbackController.text = text;
        }
      }
    } finally {
      _syncingControllerText = false;
    }
  }

  void _handleEditableControllerChanged() {
    if (_syncingControllerText) return;
    final text = _controller?.text ?? _fallbackController.text;
    if (text == widget.document.currentText) return;
    if (_fallbackController.text != text) {
      _fallbackController.text = text;
    }
    widget.onChanged(text);
    _refreshAlignment(currentText: text);
  }

  void _handleFallbackChanged(String text) {
    if (_syncingControllerText || text == widget.document.currentText) return;
    widget.onChanged(text);
    _refreshAlignment(currentText: text);
  }

  void _refreshAlignment({bool notify = true, String? currentText}) {
    final next = _diffMemo.resolve(
      widget.baseline,
      currentText ?? _editableDisplayedText,
      widget.whitespaceMode,
    );
    if (identical(next, _diffSnapshot)) return;
    _diffSnapshot = next;
    _applyAlignmentDecorations();
    if (notify && mounted) setState(() {});
  }

  void _applyAlignmentDecorations() {
    // Reuse the same visual row projection that produced line-level spacers.
    final ranges = _diffSnapshot.ranges;
    _leftFallbackController.updateHighlightRanges(ranges.left);
    _fallbackController.updateHighlightRanges(ranges.right);
    if (_usesCodeForge) {
      for (final (controller, positions) in [
        (
          _leftController!,
          _codeForgeDiffHighlightRanges(_diffSnapshot.oldText, ranges.left),
        ),
        (
          _controller!,
          _codeForgeDiffHighlightRanges(_diffSnapshot.newText, ranges.right),
        ),
      ]) {
        controller.searchHighlights = [
          for (final position in positions)
            code_forge.SearchHighlight(
              start: position.start,
              end: position.end,
            ),
        ];
        controller.searchHighlightsChanged = true;
      }
    }
    if (!_usesCodeForge) return;
    const spacerColor = Colors.transparent;
    _leftController!.setGitDiffDecorations(
      addedRanges: _editableChangedLineRanges(_alignment.oldChangedLines),
      removedRanges: _editableSpacerRanges(_alignment.oldSpacers),
      addedColor: AleraTokens.error,
      removedColor: spacerColor,
    );
    _controller!.setGitDiffDecorations(
      addedRanges: _editableChangedLineRanges(_alignment.newChangedLines),
      removedRanges: _editableSpacerRanges(_alignment.newSpacers),
      addedColor: AleraTokens.success,
      removedColor: spacerColor,
    );
  }

  void _syncHorizontalFromLeft() => _syncScrollOffset(
    _leftHorizontalController,
    _rightHorizontalController,
    horizontal: true,
  );

  void _syncHorizontalFromRight() => _syncScrollOffset(
    _rightHorizontalController,
    _leftHorizontalController,
    horizontal: true,
  );

  void _syncVerticalFromLeft() => _syncScrollOffset(
    _leftVerticalController,
    _rightVerticalController,
    horizontal: false,
  );

  void _syncVerticalFromRight() => _syncScrollOffset(
    _rightVerticalController,
    _leftVerticalController,
    horizontal: false,
  );

  void _syncScrollOffset(
    ScrollController source,
    ScrollController target, {
    required bool horizontal,
  }) {
    if (!source.hasClients || !target.hasClients) return;
    if (horizontal ? _syncingHorizontal : _syncingVertical) return;
    final targetPosition = target.position;
    final nextOffset = source.offset.clamp(
      targetPosition.minScrollExtent,
      targetPosition.maxScrollExtent,
    );
    if ((target.offset - nextOffset).abs() < 0.5) return;
    if (horizontal) {
      _syncingHorizontal = true;
    } else {
      _syncingVertical = true;
    }
    try {
      target.jumpTo(nextOffset);
    } finally {
      if (horizontal) {
        _syncingHorizontal = false;
      } else {
        _syncingVertical = false;
      }
    }
  }

  double _sharedContentWidth(BuildContext context, TextStyle textStyle) {
    final painter = TextPainter(
      textDirection: Directionality.of(context),
      maxLines: 1,
    );
    var maxWidth = 0.0;
    for (final content in <String>[
      widget.baseline,
      widget.document.currentText,
    ]) {
      painter.text = TextSpan(
        text: _widestDiffLineCandidate(content),
        style: textStyle,
      );
      painter.layout();
      maxWidth = math.max(maxWidth, painter.width);
    }
    return maxWidth * 1.08 + AleraTokens.space24;
  }

  @override
  Widget build(BuildContext context) {
    final stats = _LiveDiffStats(
      added: _alignment.added,
      removed: _alignment.removed,
    );
    const lineHeight = 18.0;
    final fallbackHeight = (_alignment.visualLineCount * lineHeight + 72).clamp(
      260.0,
      620.0,
    );
    final viewportHeight = widget.viewportHeight;
    final height =
        viewportHeight != null && viewportHeight.isFinite && viewportHeight > 0
        ? viewportHeight
        : fallbackHeight;
    final textStyle = widget.syntax.textStyle;

    Widget buildPane({required bool isLeft}) {
      final horizontalController = isLeft
          ? _leftHorizontalController
          : _rightHorizontalController;
      final verticalController = isLeft
          ? _leftVerticalController
          : _rightVerticalController;
      final focusNode = isLeft ? _leftFocusNode : _rightFocusNode;
      final side = isLeft ? 'original' : 'editor';
      if (!_usesCodeForge) {
        final fallbackController = isLeft
            ? _leftFallbackController
            : _fallbackController;
        return LayoutBuilder(
          builder: (context, constraints) {
            final contentWidth = math.max(
              constraints.maxWidth,
              _sharedContentWidth(context, textStyle),
            );
            return Scrollbar(
              key: ValueKey<String>(
                'git-diff-working-tree-$side-x-scrollbar-${widget.file.path}',
              ),
              controller: horizontalController,
              thumbVisibility: true,
              scrollbarOrientation: ScrollbarOrientation.bottom,
              notificationPredicate: (notification) =>
                  notification.metrics.axis == Axis.horizontal,
              child: SingleChildScrollView(
                controller: horizontalController,
                scrollDirection: Axis.horizontal,
                physics: const _NoImplicitHorizontalScrollPhysics(),
                child: SizedBox(
                  width: contentWidth,
                  height: constraints.maxHeight,
                  child: Scrollbar(
                    key: ValueKey<String>(
                      'git-diff-working-tree-$side-y-scrollbar-${widget.file.path}',
                    ),
                    controller: verticalController,
                    thumbVisibility: true,
                    notificationPredicate: (notification) =>
                        notification.metrics.axis == Axis.vertical,
                    child: TextField(
                      key: ValueKey<String>(
                        'git-diff-working-tree-$side-${widget.file.path}',
                      ),
                      controller: fallbackController,
                      focusNode: focusNode,
                      scrollController: verticalController,
                      expands: true,
                      maxLines: null,
                      minLines: null,
                      readOnly: isLeft,
                      enableInteractiveSelection: true,
                      keyboardType: TextInputType.multiline,
                      style: textStyle,
                      decoration: const InputDecoration(
                        border: InputBorder.none,
                        filled: false,
                        contentPadding: workspaceDiffEditorContentPadding,
                      ),
                      onChanged: isLeft ? null : _handleFallbackChanged,
                    ),
                  ),
                ),
              ),
            );
          },
        );
      }
      final controller = isLeft ? _leftController! : _controller!;
      final undoController = isLeft ? _leftUndoController! : _undoController!;
      return Scrollbar(
        key: ValueKey<String>(
          'git-diff-working-tree-$side-x-scrollbar-${widget.file.path}',
        ),
        controller: horizontalController,
        thumbVisibility: true,
        scrollbarOrientation: ScrollbarOrientation.bottom,
        notificationPredicate: (notification) =>
            notification.metrics.axis == Axis.horizontal,
        child: Scrollbar(
          key: ValueKey<String>(
            'git-diff-working-tree-$side-y-scrollbar-${widget.file.path}',
          ),
          controller: verticalController,
          thumbVisibility: true,
          notificationPredicate: (notification) =>
              notification.metrics.axis == Axis.vertical,
          child: code_forge.CodeForge(
            key: ValueKey<String>(
              'git-diff-working-tree-$side-${widget.file.path}',
            ),
            controller: controller,
            undoController: undoController,
            verticalScrollController: verticalController,
            horizontalScrollController: horizontalController,
            focusNode: focusNode,
            readOnly: isLeft,
            autoFocus: false,
            lineWrap: false,
            enableFolding: false,
            enableGuideLines: false,
            enableGutter: true,
            enableGutterDivider: false,
            enableLocalSuggestions: false,
            enableNativeSyntax: false,
            language: widget.syntax.language,
            languageId: widget.syntax.languageId,
            editorTheme: widget.syntax.editorTheme,
            matchHighlightStyle: code_forge.MatchHighlightStyle(
              currentMatchStyle: TextStyle(
                backgroundColor: _diffIntralineHighlightColor(
                  isLeft ? GitDiffLineKind.deletion : GitDiffLineKind.addition,
                ),
              ),
              otherMatchStyle: TextStyle(
                backgroundColor: _diffIntralineHighlightColor(
                  isLeft ? GitDiffLineKind.deletion : GitDiffLineKind.addition,
                ),
              ),
            ),
            textStyle: textStyle,
            innerPadding: workspaceDiffEditorContentPadding,
          ),
        ),
      );
    }

    return CallbackShortcuts(
      bindings: <ShortcutActivator, VoidCallback>{
        const SingleActivator(LogicalKeyboardKey.keyS, control: true):
            widget.onSave,
        const SingleActivator(LogicalKeyboardKey.keyS, meta: true):
            widget.onSave,
      },
      child: SizedBox(
        height: height,
        child: Column(
          crossAxisAlignment: .stretch,
          children: <Widget>[
            Container(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
                vertical: AleraTokens.space6,
              ),
              decoration: const BoxDecoration(
                color: AleraTokens.surfaceVariant,
                border: Border(
                  bottom: BorderSide(color: AleraTokens.borderSubtle),
                ),
              ),
              child: Row(
                children: <Widget>[
                  const Expanded(child: Text('Original · Read Only')),
                  Expanded(
                    child: Row(
                      children: <Widget>[
                        const Expanded(
                          child: Text(
                            'Workspace · Editable',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                        if (stats.added > 0)
                          Text(
                            '+${stats.added}',
                            style: const TextStyle(color: AleraTokens.success),
                          ),
                        if (stats.removed > 0) ...<Widget>[
                          const SizedBox(width: AleraTokens.space6),
                          Text(
                            '-${stats.removed}',
                            style: const TextStyle(color: AleraTokens.error),
                          ),
                        ],
                        const SizedBox(width: AleraTokens.space8),
                        AleraIconButton(
                          tooltip: widget.document.saving
                              ? 'Saving File'
                              : 'Save File',
                          icon: widget.document.saving
                              ? AleraIcons.loading
                              : AleraIcons.save,
                          onPressed:
                              widget.document.dirty && !widget.document.saving
                              ? widget.onSave
                              : null,
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            if (widget.document.error != null)
              const _DiffBanner(message: 'Could not save workspace file.'),
            Expanded(
              child: Row(
                crossAxisAlignment: .stretch,
                children: <Widget>[
                  Expanded(
                    child: DecoratedBox(
                      decoration: const BoxDecoration(
                        border: Border(
                          right: BorderSide(color: AleraTokens.borderSubtle),
                        ),
                      ),
                      child: buildPane(isLeft: true),
                    ),
                  ),
                  Expanded(child: buildPane(isLeft: false)),
                  SizedBox(
                    width: _DiffOverviewRuler.width,
                    child: _DiffOverviewRuler(
                      key: ValueKey<String>(
                        'git-diff-working-tree-overview-${widget.file.path}',
                      ),
                      changes: _alignment.changes,
                      lineCount: math.max(_alignment.visualLineCount, 1),
                      scrollController: _rightVerticalController,
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
