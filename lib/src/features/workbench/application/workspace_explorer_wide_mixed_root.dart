part of 'workspace_explorer_flatten_strategy.dart';

const _wideRootBlockSize = 128;

/// Leaf-only blocks own one contiguous row buffer. Their direct-child
/// offsets already live in the validated wide layout, so no branch map,
/// per-file list, or block-local lookup index is required.
final class _WideRootBlock {
  _WideRootBlock(
    Map<String, _VisibleBranch> branches,
    String root, {
    required bool singlePathLookup,
  }) : branches = branches,
       rows = _SegmentedVisibleRows(
         branches,
         parentId: root,
         singlePathLookup: singlePathLookup,
       );

  _WideRootBlock.files(this.rows) : branches = null;

  final Map<String, _VisibleBranch>? branches;
  final List<tree.VisibleNode> rows;

  bool get compact => branches == null;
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
  }) : this._(
         rootId,
         layout,
         blocks,
         header,
         _WideRootStorage(blocks, header),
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
    final block = layout.blockFor(id);
    return block == null ? null : blocks[block].branches?[id];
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
    final local = (entry.rows as _SegmentedVisibleRows)._indexOnPath(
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
        final local = (entry.rows as _SegmentedVisibleRows).indexOfVisibleNode(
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

final class _WideRootStorage extends ListBase<tree.VisibleNode> {
  _WideRootStorage(this.blocks, this.header) {
    var offset = header == null ? 0 : 1;
    for (final block in blocks) {
      offset += block.rows.length;
      _ends.add(offset);
    }
  }

  final List<_WideRootBlock> blocks;
  final tree.VisibleNode? header;
  final _ends = <int>[];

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
