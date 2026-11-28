part of 'workspace_explorer_flatten_strategy.dart';

const _maxSpliceEditRows = 64;
const _maxSplicePieces = 256;
const _maxSpliceRetainedEdits = 512;

/// One ordered changed interval in child coordinates (without the header).
typedef _ChildSplice = ({int oldStart, int oldEnd, int newStart, int newEnd});

/// Align remaining IDs by their verified old positions. Retained IDs must
/// occur in increasing old order. Missing IDs are insertions; forward
/// jumps are deletions. Backward jumps, duplicates and over-budget edits
/// cannot be proved sparse and fall back to the complete traversal.
List<_ChildSplice>? _planSeparatedFileSplices(
  List<String> before,
  List<String> after,
  tree.IndexedVisibleRows old,
  tree.TreeData data,
  int prefix,
  int oldEnd,
  int newEnd,
) {
  final result = <_ChildSplice>[];
  var i = prefix;
  var j = prefix;
  var cost = 0;
  while (i < oldEnd || j < newEnd) {
    // No per-row map lookup for the retained runs.
    while (i < oldEnd && j < newEnd && before[i] == after[j]) {
      i++;
      j++;
    }
    if (i == oldEnd && j == newEnd) break;
    final startOld = i;
    final startNew = j;
    while (i < oldEnd || j < newEnd) {
      if (i < oldEnd && j < newEnd && before[i] == after[j]) break;
      if (j == newEnd) {
        cost += oldEnd - i;
        i = oldEnd;
      } else {
        final oldPosition = old.indexOfVisibleNode(after[j], data);
        if (oldPosition == -1) {
          j++;
          cost++;
        } else {
          final oldChild = oldPosition - 1;
          if (oldChild <= i ||
              oldChild >= oldEnd ||
              before[oldChild] != after[j]) {
            return null;
          }
          cost += oldChild - i;
          i = oldChild;
        }
      }
      if (cost > _maxSpliceEditRows) return null;
    }
    result.add((oldStart: startOld, oldEnd: i, newStart: startNew, newEnd: j));
  }
  return result;
}

/// Verify a bounded changed interval, or multiple separated intervals,
/// against the authoritative ordered child IDs. Dirty retained rows may
/// also be patched without rebuilding the intervening row buffers.
tree.IndexedVisibleRows? _trySpliceWideFiles(
  tree.IndexedVisibleRows old,
  tree.TreeNode previous,
  tree.TreeNode next,
  int depth,
  tree.TreeData data,
  Set<String> dirty, {
  required bool multiFileSplices,
  bool separatedOnly = false,
}) {
  final before = previous.childIds;
  final after = next.childIds;
  if (old.length != before.length + 1 ||
      after.length + 1 < WorkspaceExplorerFlattenStrategy._minSegmentedRows ||
      old.first.id != next.id ||
      old.first.depth != depth) {
    return null;
  }

  final common = before.length < after.length ? before.length : after.length;
  var prefix = 0;
  if (identical(before, after)) {
    prefix = common;
  } else {
    while (prefix < common && before[prefix] == after[prefix]) {
      prefix++;
    }
  }
  var oldEnd = before.length;
  var newEnd = after.length;
  while (oldEnd > prefix &&
      newEnd > prefix &&
      before[oldEnd - 1] == after[newEnd - 1]) {
    oldEnd--;
    newEnd--;
  }
  final span = oldEnd - prefix + newEnd - prefix;
  final List<_ChildSplice> regions;
  if (span <= _maxSpliceEditRows && !separatedOnly) {
    regions = span == 0
        ? const []
        : [
            (
              oldStart: prefix,
              oldEnd: oldEnd,
              newStart: prefix,
              newEnd: newEnd,
            ),
          ];
  } else {
    if (!multiFileSplices) return null;
    final separated = _planSeparatedFileSplices(
      before,
      after,
      old,
      data,
      prefix,
      oldEnd,
      newEnd,
    );
    if (separated == null) return null;
    // The Phase 44 positional overlay retains its own compaction limit.
    // Only bypass it for a genuinely separated length shift, not a
    // collection of same-position replacements or a retained-ID reorder.
    if (separatedOnly &&
        (separated.length < 2 ||
            !separated.any(
              (r) => r.oldEnd - r.oldStart != r.newEnd - r.newStart,
            ))) {
      return null;
    }
    regions = separated;
  }

  tree.VisibleNode? fileRow(String id) {
    final node = data.nodes[id];
    if (node == null ||
        node.id != id ||
        node.parentId != next.id ||
        node.type != tree.NodeType.file ||
        node.childIds.isNotEmpty ||
        id.startsWith(WorkspaceExplorerFlattenStrategy.placeholderPrefix)) {
      return null;
    }
    return WorkspaceExplorerFlattenStrategy._row(node, depth + 1);
  }

  // All edit coordinates refer to the old list, including its header.
  var cost = 0;
  final edits = <_FileRowEdit>[];
  if (!identical(previous, next)) {
    edits.add(
      _FileRowEdit(0, 1, [WorkspaceExplorerFlattenStrategy._row(next, depth)]),
    );
    cost++;
  }
  final addedIds = <String>{};
  for (final region in regions) {
    final start = region.oldStart + 1;
    final end = region.oldEnd + 1;
    cost += end - start + region.newEnd - region.newStart;
    if (cost > _maxSpliceEditRows) return null;
    final added = <tree.VisibleNode>[];
    for (var i = region.newStart; i < region.newEnd; i++) {
      final id = after[i];
      if (!addedIds.add(id)) return null;
      final oldIndex = old.indexOfVisibleNode(id, data);
      // A retained ID cannot appear in a new buffer. A replacement may
      // reuse an ID only within its own discarded interval.
      if (oldIndex >= 0 && (oldIndex < start || oldIndex >= end)) return null;
      final row = fileRow(id);
      if (row == null) return null;
      added.add(row);
    }
    edits.add(_FileRowEdit(start, end, added));
  }

  for (final id in dirty) {
    final index = old.indexOfVisibleNode(id, data);
    if (index <= 0) continue;
    var shift = 0;
    var replaced = false;
    for (final region in regions) {
      final start = region.oldStart + 1;
      final end = region.oldEnd + 1;
      if (index < start) break;
      if (index < end) {
        replaced = true;
        break;
      }
      shift += region.newEnd - region.newStart - (end - start);
    }
    if (replaced) continue;
    final newIndex = index + shift;
    if (newIndex <= 0 || newIndex > after.length || after[newIndex - 1] != id) {
      return null;
    }
    final row = fileRow(id);
    if (row == null || ++cost > _maxSpliceEditRows) return null;
    edits.add(_FileRowEdit(index, index + 1, [row]));
  }
  if (cost > _maxSpliceEditRows) return null;
  if (edits.isEmpty) return old;

  // A zero-length insertion at a boundary precedes replacement of that row.
  edits.sort((a, b) {
    final byStart = a.start.compareTo(b.start);
    return byStart != 0 ? byStart : a.end.compareTo(b.end);
  });
  final storage = old is _SplicedFileRows
      ? old._storage
      : _FilePieceStorage(old as _DirectFileRows, [
          _FilePiece.base(0, old.length),
        ]);
  return storage.withEdits(edits);
}

final class _FileRowEdit {
  _FileRowEdit(this.start, this.end, this.rows);
  final int start;
  final int end;
  final List<tree.VisibleNode> rows;
}

/// A slice of one immutable compact base, or a small owned row buffer.
/// Pieces never refer to other piece snapshots.
final class _FilePiece {
  _FilePiece.base(int start, this.length) : baseStart = start, added = null;

  _FilePiece.added(List<tree.VisibleNode> rows)
    : baseStart = null,
      added = rows,
      length = rows.length;

  final int? baseStart;
  final List<tree.VisibleNode>? added;
  final int length;

  _FilePiece slice(int start, int end) {
    if (start == 0 && end == length) return this;
    final base = baseStart;
    return base != null
        ? _FilePiece.base(base + start, end - start)
        : _FilePiece.added(added!.sublist(start, end));
  }
}

final class _SplicedFileRows extends UnmodifiableListView<tree.VisibleNode>
    implements tree.IndexedVisibleRows {
  _SplicedFileRows(this._storage) : super(_storage);

  final _FilePieceStorage _storage;

  bool get _hasIndex => _storage.base._hasIndex;

  @override
  Iterator<tree.VisibleNode> get iterator => getRange(0, length).iterator;

  @override
  Iterable<tree.VisibleNode> getRange(int start, int end) =>
      _storage.getRange(start, end);

  @override
  int indexOfVisibleNode(String nodeId, tree.TreeData data) =>
      _storage.indexOfId(nodeId, data);
}

final class _FilePieceStorage extends ListBase<tree.VisibleNode> {
  _FilePieceStorage(this.base, this.pieces) {
    var offset = 0;
    for (final piece in pieces) {
      final start = piece.baseStart;
      if (start != null) {
        _baseRanges.add((
          start: start,
          end: start + piece.length,
          offset: offset,
        ));
      } else {
        final rows = piece.added!;
        for (var i = 0; i < rows.length; i++) {
          _addedIndexes[rows[i].id] = offset + i;
        }
      }
      offset += piece.length;
      _ends.add(offset);
    }
  }

  // The base may itself have Phase 44's bounded same-position overlay.
  // It is frozen here; subsequent splices keep sharing the same base.
  final _DirectFileRows base;
  final List<_FilePiece> pieces;
  final _ends = <int>[];
  final _baseRanges = <({int start, int end, int offset})>[];
  final _addedIndexes = <String, int>{};

  @override
  int get length => _ends.isEmpty ? 0 : _ends.last;

  int _pieceIndex(int index) {
    var low = 0;
    var high = _ends.length;
    while (low < high) {
      final mid = (low + high) >> 1;
      if (_ends[mid] <= index) {
        low = mid + 1;
      } else {
        high = mid;
      }
    }
    return low;
  }

  int _startOf(int index) => index == 0 ? 0 : _ends[index - 1];

  @override
  tree.VisibleNode operator [](int index) {
    RangeError.checkValidIndex(index, this);
    final pieceIndex = _pieceIndex(index);
    final piece = pieces[pieceIndex];
    final local = index - _startOf(pieceIndex);
    final start = piece.baseStart;
    return start != null ? base[start + local] : piece.added![local];
  }

  @override
  set length(int value) => throw UnsupportedError('Immutable visible rows');

  @override
  void operator []=(int index, tree.VisibleNode value) =>
      throw UnsupportedError('Immutable visible rows');

  @override
  Iterable<tree.VisibleNode> getRange(int start, int end) {
    RangeError.checkValidRange(start, end, length);
    return _range(start, end);
  }

  Iterable<tree.VisibleNode> _range(int start, int end) sync* {
    if (start == end) return;
    var index = start;
    var i = _pieceIndex(start);
    while (index < end) {
      final piece = pieces[i];
      final offset = _startOf(i);
      final limit = end < _ends[i] ? end : _ends[i];
      final baseStart = piece.baseStart;
      if (baseStart != null) {
        yield* base.getRange(
          baseStart + index - offset,
          baseStart + limit - offset,
        );
      } else {
        yield* piece.added!.getRange(index - offset, limit - offset);
      }
      index = limit;
      i++;
    }
  }

  int indexOfId(String id, tree.TreeData data) {
    final added = _addedIndexes[id];
    if (added != null) return added;
    final baseIndex = base.indexOfVisibleNode(id, data);
    if (baseIndex < 0) return -1;
    // Base pieces are disjoint and remain in their original order.
    var low = 0;
    var high = _baseRanges.length;
    while (low < high) {
      final mid = (low + high) >> 1;
      if (_baseRanges[mid].end <= baseIndex) {
        low = mid + 1;
      } else {
        high = mid;
      }
    }
    if (low == _baseRanges.length) return -1;
    final range = _baseRanges[low];
    return baseIndex < range.start
        ? -1
        : range.offset + baseIndex - range.start;
  }

  _SplicedFileRows? withEdits(List<_FileRowEdit> edits) {
    final next = <_FilePiece>[];

    void append(_FilePiece piece) {
      if (piece.length == 0) return;
      final start = piece.baseStart;
      if (next.isNotEmpty && start != null) {
        final last = next.last;
        if (last.baseStart != null && last.baseStart! + last.length == start) {
          next[next.length - 1] = _FilePiece.base(
            last.baseStart!,
            last.length + piece.length,
          );
          return;
        }
      }
      next.add(piece);
    }

    void appendRange(int start, int end) {
      if (start == end) return;
      var i = _pieceIndex(start);
      var position = start;
      while (position < end) {
        final offset = _startOf(i);
        final limit = end < _ends[i] ? end : _ends[i];
        append(pieces[i].slice(position - offset, limit - offset));
        position = limit;
        i++;
      }
    }

    var cursor = 0;
    for (final edit in edits) {
      if (edit.start < cursor || edit.end < edit.start || edit.end > length) {
        return null;
      }
      appendRange(cursor, edit.start);
      if (edit.rows.isNotEmpty) append(_FilePiece.added(edit.rows));
      cursor = edit.end;
    }
    appendRange(cursor, length);

    // Bound both fragmentation and obsolete base retention, not just
    // insertions. A failed bound returns to full verified traversal.
    if (next.length > _maxSplicePieces) return null;
    var retainedBaseRows = 0;
    var addedRows = 0;
    for (final piece in next) {
      if (piece.baseStart != null) {
        retainedBaseRows += piece.length;
      } else {
        addedRows += piece.length;
      }
    }
    if (addedRows + base.length - retainedBaseRows > _maxSpliceRetainedEdits) {
      return null;
    }
    return _SplicedFileRows(_FilePieceStorage(base, next));
  }
}
