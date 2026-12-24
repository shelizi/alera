part of 'workspace_git_diff_surface.dart';

final class _IntralineRange {
  const _IntralineRange(this.start, this.end);

  final int start;
  final int end;
}

final class _IntralinePair {
  const _IntralinePair({required this.left, required this.right});

  final List<_IntralineRange> left;
  final List<_IntralineRange> right;
}

final class _IntralineRune {
  const _IntralineRune({
    required this.value,
    required this.start,
    required this.end,
  });

  final int value;
  final int start;
  final int end;
}

const int _maxIntralineLcsCells = 65536;
const int _maxDiffMyersChars = 8192;
const int _maxDiffMyersEdits = 64;
const int _maxDiffMyersWork = 32768;
const int _maxLongLineAlignmentWork = 4194304;

class _DiffMyersBudget {
  _DiffMyersBudget(this.remaining);
  int remaining;
}

// Mirror the shared Rust bounded shortest-edit-script path for callers
// without native projection data. Never allocate a full long-line matrix.
List<(int, int, int)>? _boundedDiffEqualRuns(
  int leftLength,
  int rightLength,
  bool Function(int, int) equal,
  _DiffMyersBudget budget,
) {
  if (leftLength + rightLength > _maxDiffMyersChars ||
      (leftLength - rightLength).abs() > _maxDiffMyersEdits) {
    return null;
  }
  var local = _maxDiffMyersWork;
  bool spend() {
    if (local == 0 || budget.remaining == 0) return false;
    local--;
    budget.remaining--;
    return true;
  }

  final cap = math.min(leftLength + rightLength, _maxDiffMyersEdits);
  final offset = cap + 1;
  final frontier = List<int>.filled(2 * cap + 3, 0);
  final trace = <List<int>>[];
  for (var edits = 0; edits <= cap; edits++) {
    trace.add(List<int>.of(frontier));
    for (var diagonal = -edits; diagonal <= edits; diagonal += 2) {
      if (!spend()) return null;
      final index = offset + diagonal;
      final down =
          diagonal == -edits ||
          (diagonal != edits && frontier[index - 1] < frontier[index + 1]);
      var x = down ? frontier[index + 1] : frontier[index - 1] + 1;
      var y = x - diagonal;
      while (x >= 0 && y >= 0 && x < leftLength && y < rightLength) {
        if (!spend()) return null;
        if (!equal(x, y)) break;
        x++;
        y++;
      }
      frontier[index] = x;
      if (x != leftLength || y != rightLength) continue;
      final runs = <(int, int, int)>[];
      for (var step = edits; step > 0; step--) {
        final old = trace[step];
        final k = x - y;
        final index = offset + k;
        final previousK =
            k == -step || (k != step && old[index - 1] < old[index + 1])
            ? k + 1
            : k - 1;
        final previousX = old[offset + previousK];
        final previousY = previousX - previousK;
        final len = math.min(x - previousX, y - previousY);
        if (len > 0) runs.add((x - len, y - len, len));
        x = previousX;
        y = previousY;
      }
      if (x > 0) runs.add((0, 0, x));
      return runs.reversed.toList(growable: false);
    }
  }
  return null;
}

// Keep the whole-line tint subtle while making the characters that actually
// changed easy to distinguish against Alera's dark surface.
const double _diffIntralineHighlightAlpha = 0.45;

Color _diffIntralineHighlightColor(GitDiffLineKind kind) => switch (kind) {
  GitDiffLineKind.addition => AleraTokens.success.withValues(
    alpha: _diffIntralineHighlightAlpha,
  ),
  GitDiffLineKind.deletion => AleraTokens.error.withValues(
    alpha: _diffIntralineHighlightAlpha,
  ),
  _ => Colors.transparent,
};

List<_IntralineRune> _intralineRunes(String text) {
  final result = <_IntralineRune>[];
  var offset = 0;
  for (final rune in text.runes) {
    final width = rune > 0xffff ? 2 : 1;
    result.add(_IntralineRune(value: rune, start: offset, end: offset + width));
    offset += width;
  }
  return result;
}

List<_IntralineRange> _rangesFromChangedRunes(
  List<_IntralineRune> runes,
  List<bool> changed,
) {
  if (runes.isEmpty) return const <_IntralineRange>[];
  final ranges = <_IntralineRange>[];
  int? start;
  for (var index = 0; index < runes.length; index += 1) {
    if (changed[index]) {
      start ??= runes[index].start;
      continue;
    }
    if (start != null) {
      ranges.add(_IntralineRange(start, runes[index - 1].end));
      start = null;
    }
  }
  if (start != null) {
    ranges.add(_IntralineRange(start, runes.last.end));
  }
  return ranges;
}

_IntralinePair _fallbackIntralineDiff(
  List<_IntralineRune> left,
  List<_IntralineRune> right,
) {
  var prefix = 0;
  while (prefix < left.length &&
      prefix < right.length &&
      left[prefix].value == right[prefix].value) {
    prefix += 1;
  }
  var leftEnd = left.length;
  var rightEnd = right.length;
  while (leftEnd > prefix &&
      rightEnd > prefix &&
      left[leftEnd - 1].value == right[rightEnd - 1].value) {
    leftEnd -= 1;
    rightEnd -= 1;
  }
  final runs = _boundedDiffEqualRuns(
    leftEnd - prefix,
    rightEnd - prefix,
    (i, j) => left[prefix + i].value == right[prefix + j].value,
    _DiffMyersBudget(_maxDiffMyersWork),
  );
  if (runs != null) {
    final leftChanged = List<bool>.filled(left.length, false);
    final rightChanged = List<bool>.filled(right.length, false);
    leftChanged.fillRange(prefix, leftEnd, true);
    rightChanged.fillRange(prefix, rightEnd, true);
    for (final (i, j, len) in runs) {
      leftChanged.fillRange(prefix + i, prefix + i + len, false);
      rightChanged.fillRange(prefix + j, prefix + j + len, false);
    }
    return _IntralinePair(
      left: _rangesFromChangedRunes(left, leftChanged),
      right: _rangesFromChangedRunes(right, rightChanged),
    );
  }
  return _IntralinePair(
    left: leftEnd > prefix
        ? <_IntralineRange>[
            _IntralineRange(left[prefix].start, left[leftEnd - 1].end),
          ]
        : const <_IntralineRange>[],
    right: rightEnd > prefix
        ? <_IntralineRange>[
            _IntralineRange(right[prefix].start, right[rightEnd - 1].end),
          ]
        : const <_IntralineRange>[],
  );
}

_IntralinePair _intralineDiff(String leftText, String rightText) {
  if (leftText == rightText) {
    return const _IntralinePair(
      left: <_IntralineRange>[],
      right: <_IntralineRange>[],
    );
  }
  final left = _intralineRunes(leftText);
  final right = _intralineRunes(rightText);
  if (left.isEmpty || right.isEmpty) {
    return _IntralinePair(
      left: left.isEmpty
          ? const <_IntralineRange>[]
          : <_IntralineRange>[_IntralineRange(0, leftText.length)],
      right: right.isEmpty
          ? const <_IntralineRange>[]
          : <_IntralineRange>[_IntralineRange(0, rightText.length)],
    );
  }
  if (left.length * right.length > _maxIntralineLcsCells) {
    return _fallbackIntralineDiff(left, right);
  }

  final width = right.length + 1;
  final lcs = List<int>.filled((left.length + 1) * width, 0);
  for (var leftIndex = left.length - 1; leftIndex >= 0; leftIndex -= 1) {
    for (var rightIndex = right.length - 1; rightIndex >= 0; rightIndex -= 1) {
      final cell = leftIndex * width + rightIndex;
      if (left[leftIndex].value == right[rightIndex].value) {
        lcs[cell] = 1 + lcs[(leftIndex + 1) * width + rightIndex + 1];
      } else {
        lcs[cell] = math.max(
          lcs[(leftIndex + 1) * width + rightIndex],
          lcs[leftIndex * width + rightIndex + 1],
        );
      }
    }
  }

  final leftChanged = List<bool>.filled(left.length, true);
  final rightChanged = List<bool>.filled(right.length, true);
  var leftIndex = 0;
  var rightIndex = 0;
  while (leftIndex < left.length && rightIndex < right.length) {
    if (left[leftIndex].value == right[rightIndex].value) {
      leftChanged[leftIndex] = false;
      rightChanged[rightIndex] = false;
      leftIndex += 1;
      rightIndex += 1;
      continue;
    }
    final skipLeft = lcs[(leftIndex + 1) * width + rightIndex];
    final skipRight = lcs[leftIndex * width + rightIndex + 1];
    if (skipLeft >= skipRight) {
      leftIndex += 1;
    } else {
      rightIndex += 1;
    }
  }
  return _IntralinePair(
    left: _rangesFromChangedRunes(left, leftChanged),
    right: _rangesFromChangedRunes(right, rightChanged),
  );
}

List<_IntralineRange> _fullIntralineRange(String text) => text.isEmpty
    ? const <_IntralineRange>[]
    : <_IntralineRange>[_IntralineRange(0, text.length)];

_IntralinePair _intralinePairForSides(
  _DiffSideLine? left,
  _DiffSideLine? right,
) {
  final isDeletion = left?.kind == GitDiffLineKind.deletion;
  final isAddition = right?.kind == GitDiffLineKind.addition;
  if (isDeletion && isAddition) {
    if (left!.nativeRanges != null && right!.nativeRanges != null) {
      return _IntralinePair(
        left: left.nativeRanges!,
        right: right.nativeRanges!,
      );
    }
    return _pairedIntralineDiff(left.text, right!.text);
  }
  return _IntralinePair(
    left: isDeletion
        ? (left!.nativeRanges ?? _fullIntralineRange(left.text))
        : const <_IntralineRange>[],
    right: isAddition
        ? (right!.nativeRanges ?? _fullIntralineRange(right.text))
        : const <_IntralineRange>[],
  );
}

/// Unrelated lines can share a row. Their common letters mean nothing, so both
/// are marked as a whole.
_IntralinePair _pairedIntralineDiff(String left, String right) =>
    _diffLineMatchScore(
          left,
          right,
          _DiffMyersBudget(_maxLongLineAlignmentWork),
        ) ==
        0
    ? _IntralinePair(
        left: _fullIntralineRange(left),
        right: _fullIntralineRange(right),
      )
    : _intralineDiff(left, right);

const int _maxDiffLineAlignmentCells = 4096;

int _diffLineMatchScore(String left, String right, _DiffMyersBudget budget) {
  if (left == right) return 2000;
  final a = left.trim().runes.toList(growable: false);
  final b = right.trim().runes.toList(growable: false);
  if (a.isEmpty || b.isEmpty) return 0;
  var prefix = 0;
  while (prefix < a.length && prefix < b.length && a[prefix] == b[prefix]) {
    prefix++;
  }
  var suffix = 0;
  while (suffix < a.length - prefix &&
      suffix < b.length - prefix &&
      a[a.length - suffix - 1] == b[b.length - suffix - 1]) {
    suffix++;
  }
  final anchored = prefix + suffix;
  var common = anchored;
  if (a.length * b.length <= 4096) {
    final below = List<int>.filled(b.length + 1, 0);
    final row = List<int>.filled(b.length + 1, 0);
    for (var i = a.length - 1; i >= 0; i--) {
      row[b.length] = 0;
      for (var j = b.length - 1; j >= 0; j--) {
        row[j] = a[i] == b[j]
            ? 1 + below[j + 1]
            : math.max(below[j], row[j + 1]);
      }
      for (var j = 0; j <= b.length; j++) {
        below[j] = row[j];
      }
    }
    common = below[0];
  } else if (anchored >= 32 &&
      a.length + b.length <= _maxDiffMyersChars &&
      budget.remaining > 0) {
    final runs = _boundedDiffEqualRuns(
      a.length - prefix - suffix,
      b.length - prefix - suffix,
      (i, j) => a[prefix + i] == b[prefix + j],
      budget,
    );
    if (runs != null) {
      for (final (_, _, len) in runs) {
        common += len;
      }
    }
  }
  final score = 200 * (7 * common + 3 * anchored) ~/ (a.length + b.length);
  return score >= 480 ? score : 0;
}

List<(int?, int?)> _alignDiffChangedLines(
  List<String> oldLines,
  List<String> newLines,
) {
  final height = oldLines.length;
  final width = newLines.length;
  if (height == 0) {
    return [for (var j = 0; j < width; j++) (null, j)];
  }
  if (width == 0) {
    return [for (var i = 0; i < height; i++) (i, null)];
  }
  if (height * width > _maxDiffLineAlignmentCells) {
    return _alignLargeDiffChangedLines(oldLines, newLines);
  }

  final stride = width + 1;
  final matches = List<int>.filled(height * width, 0);
  final best = List<int>.filled((height + 1) * stride, 0);
  final myersBudget = _DiffMyersBudget(_maxLongLineAlignmentWork);
  for (var i = height - 1; i >= 0; i--) {
    for (var j = width - 1; j >= 0; j--) {
      final score = _diffLineMatchScore(oldLines[i], newLines[j], myersBudget);
      matches[i * width + j] = score;
      best[i * stride + j] = math.max(
        math.max(best[(i + 1) * stride + j], best[i * stride + j + 1]),
        score > 0 ? score + best[(i + 1) * stride + j + 1] : 0,
      );
    }
  }
  final result = <(int?, int?)>[];
  var i = 0;
  var j = 0;
  while (i < height || j < width) {
    if (i == height) {
      result.add((null, j++));
    } else if (j == width) {
      result.add((i++, null));
    } else {
      final score = matches[i * width + j];
      final skipOld = best[(i + 1) * stride + j];
      final skipNew = best[i * stride + j + 1];
      if (score > 0 &&
          score + best[(i + 1) * stride + j + 1] >=
              math.max(skipOld, skipNew)) {
        result.add((i++, j++));
      } else if (skipOld >= skipNew) {
        result.add((i++, null));
      } else {
        result.add((null, j++));
      }
    }
  }
  return result;
}

/// Letters and digits a pair must share to be worth one more gap on screen.
const int _sideBySideGapCost = 16;

/// Earlier runs considered for each run of pairs, which bounds large blocks.
const int _sideBySideLookback = 64;

final RegExp _letterOrDigit = RegExp(r'[\p{L}\p{N}]', unicode: true);

/// What a pair is worth: the letters and digits of its shorter line, weighted
/// by similarity. A lone `},` or `context,` is worth next to nothing.
int _diffPairValue(String left, String right) {
  int count(String line) => _letterOrDigit.allMatches(line).length;
  final shared = math.min(count(left), count(right));
  final a = left.trim();
  final b = right.trim();
  if (a == b) return shared;
  var prefix = 0;
  while (prefix < a.length &&
      prefix < b.length &&
      a.codeUnitAt(prefix) == b.codeUnitAt(prefix)) {
    prefix++;
  }
  return (shared + count(a.substring(0, prefix))) ~/ 2;
}

/// Mirrors `side_by_side_lines` of the shared Rust alignment. Pairs of similar
/// lines are kept while they are worth the gaps they need. All other lines
/// start at the same row on both sides.
List<(int?, int?)> _sideBySideDiffLines(
  List<String> oldLines,
  List<String> newLines,
) {
  final runs = <({int shift, List<(int, int)> pairs})>[];
  for (final (left, right) in _alignDiffChangedLines(oldLines, newLines)) {
    if (left == null || right == null) continue;
    final shift = right - left;
    if (runs.isEmpty || runs.last.shift != shift) {
      runs.add((shift: shift, pairs: []));
    }
    runs.last.pairs.add((left, right));
  }
  int gap(int a, int b) => a == b ? 0 : _sideBySideGapCost;
  final totals = <int>[];
  final previous = <int>[];
  for (var index = 0; index < runs.length; index++) {
    final run = runs[index];
    var best = -gap(0, run.shift);
    var from = -1;
    for (
      var earlier = math.max(0, index - _sideBySideLookback);
      earlier < index;
      earlier++
    ) {
      final total = totals[earlier] - gap(runs[earlier].shift, run.shift);
      if (total >= best) (best, from) = (total, earlier);
    }
    for (final (left, right) in run.pairs) {
      best += _diffPairValue(oldLines[left], newLines[right]);
    }
    totals.add(best);
    previous.add(from);
  }
  final end = newLines.length - oldLines.length;
  var best = -gap(0, end);
  var last = -1;
  for (var index = 0; index < runs.length; index++) {
    final total = totals[index] - gap(runs[index].shift, end);
    if (total >= best) (best, last) = (total, index);
  }
  final kept = <int>[];
  for (; last >= 0; last = previous[last]) {
    kept.add(last);
  }

  final rows = <(int?, int?)>[];
  var old = 0;
  var current = 0;
  void fill(int oldEnd, int newEnd) {
    while (old < oldEnd || current < newEnd) {
      rows.add((
        old < oldEnd ? old++ : null,
        current < newEnd ? current++ : null,
      ));
    }
  }

  for (final index in kept.reversed) {
    for (final (left, right) in runs[index].pairs) {
      fill(left, right);
      rows.add((old++, current++));
    }
  }
  fill(oldLines.length, newLines.length);
  return rows;
}

/// Sparse weighted monotone matching. Search near start/end/proportional
/// diagonals and include unique exact matches anywhere. Fenwick prefix maxima
/// prevent crossed pairs; candidate limits keep interactive edits bounded.
List<(int?, int?)> _alignLargeDiffChangedLines(
  List<String> oldLines,
  List<String> newLines,
) {
  final height = oldLines.length;
  final width = newLines.length;
  final positions = <String, int>{};
  for (var j = 0; j < width; j++) {
    positions.update(newLines[j], (_) => -1, ifAbsent: () => j);
  }
  final nodes = <({int i, int j, int score, int previous})>[];
  final tree = List<int>.filled(width + 1, -1);
  int scoreOf(int node) => node < 0 ? 0 : nodes[node].score;
  int query(int end) {
    var best = -1;
    for (var k = end; k > 0; k -= k & -k) {
      if (scoreOf(tree[k]) > scoreOf(best)) best = tree[k];
    }
    return best;
  }

  // At most 32,768 fuzzy comparisons per block. Very large blocks retain
  // exact unique anchors rather than inventing position-only replacements.
  final fuzzy = height <= 8192 && width <= 8192;
  final radius = fuzzy
      ? math.min(4, math.max(0, (32768 ~/ height - 3) ~/ 6))
      : 0;
  var budget = 32768;
  final myersBudget = _DiffMyersBudget(_maxLongLineAlignmentWork);
  for (var i = 0; i < height; i++) {
    final candidates = <int>{};
    final exact = positions[oldLines[i]];
    if (exact != null && exact >= 0) candidates.add(exact);
    if (fuzzy && budget > 0) {
      final centers = [i, i + width - height, i * width ~/ height];
      for (final center in centers) {
        for (var d = -radius; d <= radius; d++) {
          final j = center + d;
          if (j >= 0 && j < width) candidates.add(j);
        }
      }
    }
    final first = nodes.length;
    final ordered = candidates.toList()..sort();
    for (final j in ordered) {
      final equal = oldLines[i] == newLines[j];
      if (!equal && budget <= 0) continue;
      if (!equal) budget--;
      final score = equal
          ? 2000
          : _diffLineMatchScore(oldLines[i], newLines[j], myersBudget);
      if (score == 0) continue;
      final previous = query(j);
      nodes.add((
        i: i,
        j: j,
        score: score + scoreOf(previous),
        previous: previous,
      ));
    }
    // Update only after all candidates for this old line were evaluated.
    // Otherwise two right lines could match a single left line.
    for (var n = first; n < nodes.length; n++) {
      for (var k = nodes[n].j + 1; k <= width; k += k & -k) {
        if (scoreOf(n) > scoreOf(tree[k])) tree[k] = n;
      }
    }
  }

  final pairs = <(int, int)>[];
  for (var node = query(width); node >= 0; node = nodes[node].previous) {
    pairs.add((nodes[node].i, nodes[node].j));
  }
  final result = <(int?, int?)>[];
  var i = 0;
  var j = 0;
  for (final (oldIndex, newIndex) in pairs.reversed) {
    while (i < oldIndex) {
      result.add((i++, null));
    }
    while (j < newIndex) {
      result.add((null, j++));
    }
    result.add((i++, j++));
  }
  while (i < height) {
    result.add((i++, null));
  }
  while (j < width) {
    result.add((null, j++));
  }
  return result;
}

List<List<_IntralineRange>> _buildIntralineRangesForDiffLines(
  List<GitDiffLine> lines, {
  List<List<GitIntralineRange>>? nativeRanges,
}) {
  if (nativeRanges != null && nativeRanges.length == lines.length) {
    return nativeRanges
        .map(
          (ranges) => ranges
              .map((range) => _IntralineRange(range.start, range.end))
              .toList(growable: false),
        )
        .toList(growable: false);
  }
  final result = List<List<_IntralineRange>>.generate(
    lines.length,
    (_) => const <_IntralineRange>[],
    growable: false,
  );
  var index = 0;
  while (index < lines.length) {
    if (lines[index].kind == GitDiffLineKind.deletion) {
      final deletionStart = index;
      while (index < lines.length &&
          lines[index].kind == GitDiffLineKind.deletion) {
        index += 1;
      }
      final additionStart = index;
      while (index < lines.length &&
          lines[index].kind == GitDiffLineKind.addition) {
        index += 1;
      }
      final deletions = [
        for (var i = deletionStart; i < additionStart; i++)
          _extractContent(lines[i].text),
      ];
      final additions = [
        for (var i = additionStart; i < index; i++)
          _extractContent(lines[i].text),
      ];
      for (final (left, right) in _sideBySideDiffLines(deletions, additions)) {
        if (left != null && right != null) {
          final pair = _pairedIntralineDiff(deletions[left], additions[right]);
          result[deletionStart + left] = pair.left;
          result[additionStart + right] = pair.right;
        } else if (left != null) {
          result[deletionStart + left] = _fullIntralineRange(deletions[left]);
        } else if (right != null) {
          result[additionStart + right] = _fullIntralineRange(additions[right]);
        }
      }
      continue;
    }
    if (lines[index].kind == GitDiffLineKind.addition) {
      result[index] = _fullIntralineRange(_extractContent(lines[index].text));
    }
    index += 1;
  }
  return result;
}

TextSpan _intralineHighlightedSpan({
  required String text,
  required TextSpan baseSpan,
  required List<_IntralineRange> ranges,
  required Color background,
}) {
  if (ranges.isEmpty || text.isEmpty) return baseSpan;
  final leaves = <({String text, TextStyle? style})>[];
  var unsupportedChild = false;

  void flatten(TextSpan span, TextStyle? inherited) {
    final style = inherited?.merge(span.style) ?? span.style;
    final ownText = span.text;
    if (ownText != null && ownText.isNotEmpty) {
      leaves.add((text: ownText, style: style));
    }
    for (final child in span.children ?? const <InlineSpan>[]) {
      if (child is TextSpan) {
        flatten(child, style);
      } else {
        unsupportedChild = true;
      }
    }
  }

  flatten(baseSpan, null);
  if (unsupportedChild || leaves.map((leaf) => leaf.text).join() != text) {
    return baseSpan;
  }

  final children = <InlineSpan>[];
  var offset = 0;
  for (final leaf in leaves) {
    final leafStart = offset;
    final leafEnd = offset + leaf.text.length;
    final cuts = <int>{leafStart, leafEnd};
    for (final range in ranges) {
      if (range.end <= leafStart || range.start >= leafEnd) continue;
      cuts.add(range.start.clamp(leafStart, leafEnd));
      cuts.add(range.end.clamp(leafStart, leafEnd));
    }
    final sortedCuts = cuts.toList()..sort();
    for (var cutIndex = 0; cutIndex + 1 < sortedCuts.length; cutIndex += 1) {
      final start = sortedCuts[cutIndex];
      final end = sortedCuts[cutIndex + 1];
      if (end <= start) continue;
      final highlighted = ranges.any(
        (range) => range.start < end && range.end > start,
      );
      children.add(
        TextSpan(
          text: text.substring(start, end),
          style: highlighted
              ? (leaf.style ?? const TextStyle()).copyWith(
                  backgroundColor: background,
                )
              : leaf.style,
        ),
      );
    }
    offset = leafEnd;
  }
  return TextSpan(children: children);
}
