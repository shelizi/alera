part of 'workspace_explorer_flatten_strategy.dart';

const _wideRootBlockSize = 128;

final class _WideRootBlock {
  _WideRootBlock(this.branches, String root)
    : rows = _SegmentedVisibleRows(branches, parentId: root);
  final Map<String, _VisibleBranch> branches;
  final _SegmentedVisibleRows rows;
}

/// Root block offsets are independent of the local branch row buffers.
final class _WideMixedRootRows extends UnmodifiableListView<tree.VisibleNode>
    implements tree.IndexedVisibleRows {
  _WideMixedRootRows(
    String rootId,
    _WideRootLayout layout,
    List<_WideRootBlock> blocks,
  ) : this._(rootId, layout, blocks, _WideRootStorage(blocks));

  _WideMixedRootRows._(this.rootId, this.layout, this.blocks, this._storage)
    : super(_storage);

  final String rootId;
  final _WideRootLayout layout;
  final List<_WideRootBlock> blocks;
  final _WideRootStorage _storage;

  _VisibleBranch? branchFor(String id) {
    final block = layout.blockFor(id);
    return block == null ? null : blocks[block].branches[id];
  }

  @override
  Iterator<tree.VisibleNode> get iterator => getRange(0, length).iterator;

  @override
  Iterable<tree.VisibleNode> getRange(int start, int end) =>
      _storage.getRange(start, end);

  @override
  int indexOfVisibleNode(String nodeId, tree.TreeData data) {
    if (nodeId == rootId) return -1;
    var current = nodeId;
    final seen = <String>{};
    while (seen.add(current)) {
      final node = data.nodes[current];
      if (node == null || node.id != current) return -1;
      if (node.parentId == rootId) {
        final block = layout.blockFor(current);
        if (block == null) return -1;
        final local = blocks[block].rows.indexOfVisibleNode(nodeId, data);
        return local < 0 ? -1 : _storage.startOf(block) + local;
      }
      if (node.parentId.isEmpty) return -1;
      current = node.parentId;
    }
    return -1;
  }
}

final class _WideRootStorage extends ListBase<tree.VisibleNode> {
  _WideRootStorage(this.blocks) {
    var offset = 0;
    for (final block in blocks) {
      offset += block.rows.length;
      _ends.add(offset);
    }
  }

  final List<_WideRootBlock> blocks;
  final _ends = <int>[];

  int startOf(int block) => block == 0 ? 0 : _ends[block - 1];

  @override
  int get length => _ends.isEmpty ? 0 : _ends.last;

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
