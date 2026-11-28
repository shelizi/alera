part of 'workspace_explorer_flatten_strategy.dart';

/// Collect only the requested edges of wide child lists. The map uses
/// list identity (never TreeNode equality), so old/new graphs can share
/// checks only for the very same immutable ordered child buffer.
final class _PendingChildLinks {
  static const _wideChildCount = 256;
  static const _linearLookupLimit = 4;

  _PendingChildLinks({this.verifyCached, this.collectPositions});

  final bool? Function(String, List<String>, Set<String>)? verifyCached;
  final bool Function(String, List<String>)? collectPositions;
  final _positions = Map<List<String>, Map<String, int>>.identity();

  /// Call only after verify succeeds. An absent request means no dirty
  /// direct child edges; an uncollected request must use the old path.
  Map<String, int>? positionsFor(List<String> children) {
    if (collectPositions == null) return null;
    return _requested.containsKey(children) ? _positions[children] : const {};
  }

  final _requested =
      Map<List<String>, ({String parentId, Set<String> ids})>.identity();

  bool require(tree.TreeNode parent, String id) {
    final children = parent.childIds;
    if (children.length < _wideChildCount) {
      return children.contains(id);
    }
    (_requested[children] ??= (
      parentId: parent.id,
      ids: <String>{},
    )).ids.add(id);
    return true;
  }

  bool verify() {
    for (final entry in _requested.entries) {
      final children = entry.key;
      final remaining = entry.value.ids;
      final cached = verifyCached?.call(
        entry.value.parentId,
        children,
        remaining,
      );
      if (cached != null) {
        if (!cached) return false;
        continue;
      }
      if (collectPositions?.call(entry.value.parentId, children) ?? false) {
        // A previously validated direct-file branch has a unique row
        // per child. Save just the requested positions for row patching.
        final positions = <String, int>{};
        for (var i = 0; i < children.length; i++) {
          final id = children[i];
          if (remaining.remove(id)) {
            positions[id] = i;
            if (remaining.isEmpty) break;
          }
        }
        if (remaining.isNotEmpty) return false;
        _positions[children] = positions;
        continue;
      }
      if (remaining.length <= _linearLookupLimit) {
        // A few linear contains calls avoid hashing every child ID.
        for (final id in remaining) {
          if (!children.contains(id)) return false;
        }
        continue;
      }

      // One pass, with storage proportional to the requested edges,
      // not the size of the parent. Stop once every edge is present.
      for (final id in children) {
        if (remaining.remove(id) && remaining.isEmpty) break;
      }
      if (remaining.isNotEmpty) return false;
    }
    return true;
  }
}

/// Per-graph ancestor validation. A path may join another path already
/// walked in this publication, but must not share memoized results with
/// a distinct graph. Wide-edge membership is deferred until verify().
final class _BranchInvalidation {
  _BranchInvalidation(this.data, this.rootChildren, this.dirty, this.links);

  final tree.TreeData data;
  final bool Function(String) rootChildren;
  final Set<String> dirty;
  final _PendingChildLinks links;
  final _walked = <String>{};

  bool mark(String id) {
    if (id == data.rootId || _walked.contains(id)) return true;
    // Missing IDs are normal for additions and removals.
    if (!data.nodes.containsKey(id)) return true;

    var current = id;
    final path = <String>{};
    while (!_walked.contains(current)) {
      if (!path.add(current)) return false;
      final node = data.nodes[current];
      if (node == null || node.id != current) return false;
      if (node.parentId == data.rootId) {
        if (!rootChildren(current)) return false;
        break;
      }
      final parent = data.nodes[node.parentId];
      if (parent == null || !links.require(parent, current)) {
        return false;
      }
      current = node.parentId;
    }
    _walked.addAll(path);
    dirty.addAll(path);
    return true;
  }
}
