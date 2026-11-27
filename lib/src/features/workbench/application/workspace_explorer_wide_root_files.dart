part of 'workspace_explorer_flatten_strategy.dart';

/// Reuse the folder row buffer with an internal header at depth -1.
/// Publish only its children at depth zero, with a zero-based ID index.
final class _WideRootFileRows extends UnmodifiableListView<tree.VisibleNode>
    implements tree.IndexedVisibleRows {
  _WideRootFileRows(this._full) : super(_RootFileSlice(_full));

  final tree.IndexedVisibleRows _full;

  @override
  Iterator<tree.VisibleNode> get iterator => getRange(0, length).iterator;

  @override
  Iterable<tree.VisibleNode> getRange(int start, int end) {
    RangeError.checkValidRange(start, end, length);
    return _full.getRange(start + 1, end + 1);
  }

  @override
  int indexOfVisibleNode(String nodeId, tree.TreeData data) {
    if (nodeId == _full.first.id) return -1;
    final index = _full.indexOfVisibleNode(nodeId, data);
    return index <= 0 ? -1 : index - 1;
  }
}

final class _RootFileSlice extends ListBase<tree.VisibleNode> {
  _RootFileSlice(this._full);

  final List<tree.VisibleNode> _full;

  @override
  int get length => _full.length - 1;

  @override
  tree.VisibleNode operator [](int index) {
    RangeError.checkValidIndex(index, this);
    return _full[index + 1];
  }

  @override
  set length(int value) => throw UnsupportedError('Immutable visible rows');

  @override
  void operator []=(int index, tree.VisibleNode value) =>
      throw UnsupportedError('Immutable visible rows');
}
