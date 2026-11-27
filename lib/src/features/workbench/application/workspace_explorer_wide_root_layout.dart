part of 'workspace_explorer_flatten_strategy.dart';

const _wideRootMaxStructuralEdits = 64;
const _wideRootMaxIndexRecords = 8192;
const _wideRootMaxExtraBlocks = 256;

typedef _WideChildLocation = ({Object key, int offset});
typedef _WideRootRange = ({int start, int end, Object key});
typedef _RetainedRootRun = ({int start, int end, int nextStart});

/// One immutable compact index and a bounded overlay, never a snapshot chain.
/// Removed block keys are absent from the current layout, so obsolete entries
/// cannot authorize a root-child lookup.
final class _WideRootLayout {
  _WideRootLayout(this.ids, this.ranges, this.base, this.edits, this.retired) {
    for (var i = 0; i < ranges.length; i++) {
      blockIndexes[ranges[i].key] = i;
    }
  }

  final List<String> ids;
  final List<_WideRootRange> ranges;
  final Map<String, _WideChildLocation> base;
  final Map<String, _WideChildLocation> edits;
  final int retired;
  final blockIndexes = <Object, int>{};

  int? blockFor(String id) {
    final location = edits[id] ?? base[id];
    if (location == null) return null;
    final block = blockIndexes[location.key];
    if (block == null) return null;
    final range = ranges[block];
    final position = range.start + location.offset;
    if (position >= range.end || ids[position] != id) return null;
    return block;
  }

  /// Only use after blockFor has validated this ID and its current slot.
  int offsetOf(String id) => (edits[id] ?? base[id])!.offset;

  int? positionOf(String id) {
    final block = blockFor(id);
    if (block == null) return null;
    return ranges[block].start + offsetOf(id);
  }

  bool contains(String id) => blockFor(id) != null;

  static bool _validId(String id, String rootId) =>
      id != rootId &&
      !id.startsWith(WorkspaceExplorerFlattenStrategy.placeholderPrefix);

  static _WideRootLayout? full(List<String> ids, String rootId) {
    final ranges = <_WideRootRange>[];
    final positions = <String, _WideChildLocation>{};
    for (var start = 0; start < ids.length; start += _wideRootBlockSize) {
      final end = start + _wideRootBlockSize < ids.length
          ? start + _wideRootBlockSize
          : ids.length;
      final key = Object();
      ranges.add((start: start, end: end, key: key));
      for (var i = start; i < end; i++) {
        final id = ids[i];
        if (!_validId(id, rootId) || positions.containsKey(id)) return null;
        positions[id] = (key: key, offset: i - start);
      }
    }
    return _WideRootLayout(ids, ranges, positions, const {}, 0);
  }

  /// Prove the new list is an ordered subsequence of old IDs plus bounded
  /// unique insertions. Reordering, duplicates and wide changes fall back.
  List<_RetainedRootRun>? _runs(List<String> after, String rootId) {
    final runs = <_RetainedRootRun>[];
    final added = <String>{};
    var i = 0;
    var j = 0;
    var cost = 0;
    while (i < ids.length || j < after.length) {
      final start = i;
      final nextStart = j;
      while (i < ids.length && j < after.length && ids[i] == after[j]) {
        i++;
        j++;
      }
      if (i > start) runs.add((start: start, end: i, nextStart: nextStart));
      if (i == ids.length && j == after.length) break;
      if (j == after.length) {
        cost += ids.length - i;
        i = ids.length;
      } else {
        final id = after[j];
        final position = positionOf(id);
        if (position == null) {
          if (!_validId(id, rootId) || !added.add(id)) return null;
          j++;
          cost++;
        } else {
          if (position <= i) return null;
          cost += position - i;
          i = position;
        }
      }
      if (cost > _wideRootMaxStructuralEdits) return null;
    }
    return runs;
  }

  _WideRootLayout? splice(List<String> after, String rootId) {
    final runs = _runs(after, rootId);
    if (runs == null) return null;
    final nextRanges = <_WideRootRange>[];
    final delta = <String, _WideChildLocation>{...edits};
    var nextStart = 0;
    var reusedRows = 0;
    var oldBlock = 0;

    void fillGap(int end) {
      while (nextStart < end) {
        final limit = nextStart + _wideRootBlockSize < end
            ? nextStart + _wideRootBlockSize
            : end;
        final key = Object();
        nextRanges.add((start: nextStart, end: limit, key: key));
        for (var i = nextStart; i < limit; i++) {
          delta[after[i]] = (key: key, offset: i - nextStart);
        }
        nextStart = limit;
      }
    }

    for (final run in runs) {
      while (oldBlock < ranges.length && ranges[oldBlock].start < run.start) {
        oldBlock++;
      }
      while (oldBlock < ranges.length && ranges[oldBlock].end <= run.end) {
        final range = ranges[oldBlock++];
        final start = run.nextStart + range.start - run.start;
        fillGap(start);
        final end = start + range.end - range.start;
        nextRanges.add((start: start, end: end, key: range.key));
        reusedRows += end - start;
        nextStart = end;
      }
    }
    fillGap(after.length);

    // Bound retained obsolete entries and block fragmentation. A compact
    // rebuild retains branch rows but resets the structural index.
    final nextRetired = retired + ids.length - reusedRows;
    if (delta.length + nextRetired > _wideRootMaxIndexRecords ||
        nextRanges.length >
            (after.length + _wideRootBlockSize - 1) ~/ _wideRootBlockSize +
                _wideRootMaxExtraBlocks) {
      return null;
    }
    return _WideRootLayout(after, nextRanges, base, delta, nextRetired);
  }
}
