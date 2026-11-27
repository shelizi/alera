part of 'workspace_explorer_flatten_strategy.dart';

const _wideRootMaxStructuralEdits = 64;
const _wideRootMaxIndexRecords = 8192;
const _wideRootMaxExtraBlocks = 256;

typedef _WideChildLocation = ({Object key, int offset});
typedef _WideRootRange = ({int start, int end, Object key});
typedef _RetainedRootRun = ({int start, int end, int nextStart});

/// Packed slots use arithmetic rather than 32-bit shifts, so the same
/// representation also works on Dart targets with narrower bitwise ops.
int _wideSlot(int block, int offset) => block * _wideRootBlockSize + offset;
int _wideBlockOf(int slot) => slot ~/ _wideRootBlockSize;
int _wideOffsetOf(int slot) => slot % _wideRootBlockSize;

/// One immutable compact index and a bounded overlay, never a snapshot chain.
/// Stable integer keys are allocated once per base lineage. Retired keys
/// map to -1, and a full rebuild starts a new lineage.
final class _WideRootLayout {
  _WideRootLayout(
    this.ids,
    this.ranges,
    this.base,
    this.edits,
    this.retired, {
    required this.compact,
    required this.nextKey,
  }) : _pristine = compact && retired == 0 && edits.isEmpty,
       _denseIndexes = compact && (retired != 0 || edits.isNotEmpty)
           ? List<int>.filled(nextKey, -1)
           : null,
       _objectIndexes = compact ? null : <Object, int>{} {
    if (_pristine) return;
    final dense = _denseIndexes;
    for (var i = 0; i < ranges.length; i++) {
      final key = ranges[i].key;
      if (dense != null) {
        dense[key as int] = i;
      } else {
        _objectIndexes![key] = i;
      }
    }
  }

  final List<String> ids;
  final List<_WideRootRange> ranges;
  // The default path stores small integers, not per-child records. The
  // legacy value representation remains available for A/B measurements.
  final Map<String, Object> base;
  final Map<String, Object> edits;
  final int retired;
  final bool compact;
  final int nextKey;
  final bool _pristine;
  final List<int>? _denseIndexes;
  final Map<Object, int>? _objectIndexes;

  bool sharesKeysWith(_WideRootLayout other) => identical(base, other.base);

  int? indexOfKey(Object key) {
    final dense = _denseIndexes;
    if (_pristine) {
      return key is int && key >= 0 && key < ranges.length ? key : null;
    }
    if (dense == null) return _objectIndexes![key];
    if (key is! int || key < 0 || key >= dense.length) return null;
    final block = dense[key];
    return block < 0 ? null : block;
  }

  /// Resolve and verify the current block and local child slot together.
  /// Neither stale base entries nor retired block keys can resolve.
  int? locate(String id) {
    final value = edits[id] ?? base[id];
    if (value == null) return null;
    // Without structural changes a packed slot is already an absolute
    // child position: every original block is still in its original slot.
    if (_pristine) {
      final position = value as int;
      return position < ids.length && ids[position] == id ? position : null;
    }
    final int? block;
    final int offset;
    if (value is int) {
      final key = _wideBlockOf(value);
      final dense = _denseIndexes!;
      if (key >= dense.length) return null;
      final mapped = dense[key];
      if (mapped < 0) return null;
      block = mapped;
      offset = _wideOffsetOf(value);
    } else {
      final location = value as _WideChildLocation;
      block = indexOfKey(location.key);
      offset = location.offset;
    }
    if (block == null) return null;
    final range = ranges[block];
    final position = range.start + offset;
    if (position >= range.end || ids[position] != id) return null;
    return _wideSlot(block, offset);
  }

  int? blockFor(String id) {
    final slot = locate(id);
    return slot == null ? null : _wideBlockOf(slot);
  }

  int? positionOf(String id) {
    final slot = locate(id);
    return slot == null
        ? null
        : ranges[_wideBlockOf(slot)].start + _wideOffsetOf(slot);
  }

  bool contains(String id) => locate(id) != null;

  static bool _validId(String id, String rootId) =>
      id != rootId &&
      !id.startsWith(WorkspaceExplorerFlattenStrategy.placeholderPrefix);

  static _WideRootLayout? full(
    List<String> ids,
    String rootId, {
    required bool compact,
  }) {
    final ranges = <_WideRootRange>[];
    final positions = <String, Object>{};
    var nextKey = 0;
    for (var start = 0; start < ids.length; start += _wideRootBlockSize) {
      final end = start + _wideRootBlockSize < ids.length
          ? start + _wideRootBlockSize
          : ids.length;
      final Object key = compact ? nextKey++ : Object();
      ranges.add((start: start, end: end, key: key));
      final int packedStart = compact ? _wideSlot(key as int, 0) : 0;
      for (var i = start; i < end; i++) {
        final id = ids[i];
        if (!_validId(id, rootId)) return null;
        if (!compact && positions.containsKey(id)) return null;
        positions[id] = compact
            ? packedStart + i - start
            : (key: key, offset: i - start);
      }
    }
    // A duplicate would overwrite a map entry; no extra per-ID lookup
    // is necessary on the compact path, and invalid layouts never publish.
    if (positions.length != ids.length) return null;
    return _WideRootLayout(
      ids,
      ranges,
      positions,
      const {},
      0,
      compact: compact,
      nextKey: nextKey,
    );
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
    final delta = <String, Object>{...edits};
    var newKey = nextKey;
    var nextStart = 0;
    var reusedRows = 0;
    var oldBlock = 0;

    void fillGap(int end) {
      while (nextStart < end) {
        final limit = nextStart + _wideRootBlockSize < end
            ? nextStart + _wideRootBlockSize
            : end;
        final Object key = compact ? newKey++ : Object();
        final packedStart = compact ? _wideSlot(key as int, 0) : 0;
        nextRanges.add((start: nextStart, end: limit, key: key));
        for (var i = nextStart; i < limit; i++) {
          delta[after[i]] = compact
              ? packedStart + i - nextStart
              : (key: key, offset: i - nextStart);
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
    return _WideRootLayout(
      after,
      nextRanges,
      base,
      delta,
      nextRetired,
      compact: compact,
      nextKey: newKey,
    );
  }
}
