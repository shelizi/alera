part of 'workspace_explorer_flatten_strategy.dart';

const _wideRootBlockSize = 128;

/// Leaf-only blocks own one contiguous row buffer. Their direct-child
/// offsets already live in the validated wide layout, so no branch map,
/// per-file list, or block-local lookup index is required.
final class _WideRootBlock {
  factory _WideRootBlock(
    Map<String, _VisibleBranch> branches,
    String root, {
    required bool singlePathLookup,
    bool slotIndexed = false,
  }) {
    // The wide layout has one validated slot for each direct child.
    // Placeholder/empty branches cannot use that one-to-one mapping.
    if (slotIndexed && branches.values.every((b) => b.rows.isNotEmpty)) {
      return _WideRootBlock.slots(_WideBlockStorage(List.of(branches.values)));
    }
    return _WideRootBlock._(
      branches,
      _SegmentedVisibleRows(
        branches,
        parentId: root,
        singlePathLookup: singlePathLookup,
      ),
      null,
    );
  }

  _WideRootBlock._(this.branches, this.rows, this.slotRows);
  _WideRootBlock.files(List<tree.VisibleNode> rows) : this._(null, rows, null);
  _WideRootBlock.slots(_WideBlockStorage storage)
    : this._(null, storage, storage);

  final Map<String, _VisibleBranch>? branches;
  final List<tree.VisibleNode> rows;
  final _WideBlockStorage? slotRows;

  bool get compact => branches == null && slotRows == null;

  _VisibleBranch? branchAt(String id, int offset) {
    final slots = slotRows;
    if (slots == null) return branches?[id];
    if (offset < 0 || offset >= slots.segments.length) return null;
    final branch = slots.segments[offset];
    return branch.rows.first.id == id ? branch : null;
  }

  int indexOnPath(
    int offset,
    String nodeId,
    tree.TreeData data,
    List<String>? path,
    int cursor,
  ) {
    final slots = slotRows;
    if (slots == null) {
      return (rows as _SegmentedVisibleRows)._indexOnPath(
        nodeId,
        data,
        path,
        cursor,
      );
    }
    final child = path == null ? nodeId : path[cursor];
    final branch = branchAt(child, offset);
    if (branch == null) return -1;
    final local = branch.indexOnPath(nodeId, data, path, cursor - 1);
    return local < 0 ? -1 : slots.startOf(offset) + local;
  }

  int indexInBranch(String child, int offset, String id, tree.TreeData data) {
    final slots = slotRows;
    if (slots == null) {
      return (rows as _SegmentedVisibleRows).indexOfVisibleNode(id, data);
    }
    final branch = branchAt(child, offset);
    if (branch == null) return -1;
    final local = branch.indexOf(id, data);
    return local < 0 ? -1 : slots.startOf(offset) + local;
  }
}

/// Block offsets are independent of the local branch row buffers.
/// The optional visible header keeps nested directories on the same index.
final class _WideMixedRootRows extends UnmodifiableListView<tree.VisibleNode>
    implements tree.IndexedVisibleRows, _PathIndexedRows {
  _WideMixedRootRows(
    String rootId,
    _WideRootLayout layout,
    List<_WideRootBlock> blocks, {
    tree.VisibleNode? header,
    required bool singlePathLookup,
    List<int>? sharedEnds,
  }) : this._(
         rootId,
         layout,
         blocks,
         header,
         _WideRootStorage(blocks, header, sharedEnds),
         singlePathLookup,
       );

  _WideMixedRootRows._(
    this.rootId,
    this.layout,
    this.blocks,
    this.header,
    this._storage,
    this._singlePathLookup,
  ) : super(_storage);

  final String rootId;
  final _WideRootLayout layout;
  final List<_WideRootBlock> blocks;
  final tree.VisibleNode? header;
  final _WideRootStorage _storage;
  final bool _singlePathLookup;

  _VisibleBranch? branchFor(String id) {
    final slot = layout.locate(id);
    return slot == null
        ? null
        : blocks[_wideBlockOf(slot)].branchAt(id, _wideOffsetOf(slot));
  }

  @override
  Iterator<tree.VisibleNode> get iterator => getRange(0, length).iterator;

  @override
  Iterable<tree.VisibleNode> getRange(int start, int end) =>
      _storage.getRange(start, end);

  @override
  String get _routeParentId => rootId;

  @override
  int _routeHeaderIndex(String nodeId) =>
      header != null && nodeId == rootId ? 0 : -1;

  @override
  int _indexOnPath(
    String nodeId,
    tree.TreeData data,
    List<String>? path,
    int cursor,
  ) {
    if (cursor < 0) return _routeHeaderIndex(nodeId);
    final child = path == null ? nodeId : path[cursor];
    final slot = layout.locate(child);
    if (slot == null) return -1;
    final block = _wideBlockOf(slot);
    final entry = blocks[block];
    if (entry.compact) {
      return cursor == 0 ? _storage.startOf(block) + _wideOffsetOf(slot) : -1;
    }
    final local = entry.indexOnPath(
      _wideOffsetOf(slot),
      nodeId,
      data,
      path,
      cursor,
    );
    return local < 0 ? -1 : _storage.startOf(block) + local;
  }

  @override
  int indexOfVisibleNode(String nodeId, tree.TreeData data) {
    if (_singlePathLookup) return _lookupVisiblePath(this, nodeId, data);
    if (nodeId == rootId) return header == null ? -1 : 0;
    var current = nodeId;
    // Direct children need no ancestor-cycle allocation.
    Set<String>? seen = layout.compact ? null : <String>{};
    while (seen == null || seen.add(current)) {
      final node = data.nodes[current];
      if (node == null || node.id != current) return -1;
      if (node.parentId == rootId) {
        final slot = layout.locate(current);
        if (slot == null) return -1;
        final block = _wideBlockOf(slot);
        final entry = blocks[block];
        if (entry.compact) {
          if (current != nodeId) return -1;
          final local = _wideOffsetOf(slot);
          return _storage.startOf(block) + local;
        }
        final local = entry.indexInBranch(
          current,
          _wideOffsetOf(slot),
          nodeId,
          data,
        );
        return local < 0 ? -1 : _storage.startOf(block) + local;
      }
      if (node.parentId.isEmpty) return -1;
      seen ??= <String>{current};
      current = node.parentId;
    }
    return -1;
  }
}

/// A general wide block already has an immutable ordered child-slot index
/// in its enclosing layout. Keep only the row segments and cumulative ends.
/// Equal-length patches retain the exact old offset buffer.
final class _WideBlockStorage extends ListBase<tree.VisibleNode> {
  _WideBlockStorage(this.segments, [List<int>? ends])
    : _ends = ends ?? _buildEnds(segments);

  final List<_VisibleBranch> segments;
  final List<int> _ends;

  static List<int> _buildEnds(List<_VisibleBranch> segments) {
    var offset = 0;
    return [for (final branch in segments) offset += branch.rows.length];
  }

  _WideBlockStorage withEdits(Map<int, _VisibleBranch> edits) {
    final next = List<_VisibleBranch>.of(segments);
    var sameLengths = true;
    for (final entry in edits.entries) {
      final slot = entry.key;
      final branch = entry.value;
      sameLengths =
          sameLengths && segments[slot].rows.length == branch.rows.length;
      next[slot] = branch;
    }
    return _WideBlockStorage(next, sameLengths ? _ends : null);
  }

  int startOf(int segment) => segment == 0 ? 0 : _ends[segment - 1];

  @override
  int get length => _ends.isEmpty ? 0 : _ends.last;

  int _segmentAt(int index) {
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

  @override
  tree.VisibleNode operator [](int index) {
    RangeError.checkValidIndex(index, this);
    final segment = _segmentAt(index);
    return segments[segment].rows[index - startOf(segment)];
  }

  @override
  set length(int value) => throw UnsupportedError('Immutable visible rows');

  @override
  void operator []=(int index, tree.VisibleNode value) =>
      throw UnsupportedError('Immutable visible rows');

  @override
  Iterator<tree.VisibleNode> get iterator => getRange(0, length).iterator;

  @override
  Iterable<tree.VisibleNode> getRange(int start, int end) {
    RangeError.checkValidRange(start, end, length);
    return _range(start, end);
  }

  Iterable<tree.VisibleNode> _range(int start, int end) sync* {
    if (start == end) return;
    var segment = _segmentAt(start);
    var index = start;
    while (index < end) {
      final base = startOf(segment);
      final limit = end < _ends[segment] ? end : _ends[segment];
      yield* segments[segment].rows.getRange(index - base, limit - base);
      index = limit;
      segment++;
    }
  }
}

final class _WideRootStorage extends ListBase<tree.VisibleNode> {
  _WideRootStorage(this.blocks, this.header, [List<int>? ends])
    : _ends = ends ?? _buildEnds(blocks, header);

  static List<int> _buildEnds(
    List<_WideRootBlock> blocks,
    tree.VisibleNode? header,
  ) {
    var offset = header == null ? 0 : 1;
    return [for (final block in blocks) offset += block.rows.length];
  }

  final List<_WideRootBlock> blocks;
  final tree.VisibleNode? header;
  final List<int> _ends;

  int startOf(int block) =>
      block == 0 ? (header == null ? 0 : 1) : _ends[block - 1];

  @override
  int get length => _ends.isEmpty ? (header == null ? 0 : 1) : _ends.last;

  int _blockAt(int index) {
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

  @override
  tree.VisibleNode operator [](int index) {
    RangeError.checkValidIndex(index, this);
    if (index == 0 && header != null) return header!;
    final block = _blockAt(index);
    return blocks[block].rows[index - startOf(block)];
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
    if (start == 0 && header != null) {
      yield header!;
      start++;
      if (start == end) return;
    }
    var block = _blockAt(start);
    var index = start;
    while (index < end) {
      final base = startOf(block);
      final limit = end < _ends[block] ? end : _ends[block];
      yield* blocks[block].rows.getRange(index - base, limit - base);
      index = limit;
      block++;
    }
  }
}
