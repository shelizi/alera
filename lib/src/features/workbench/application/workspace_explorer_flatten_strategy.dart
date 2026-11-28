import 'dart:collection';

import 'package:flutter_directory_tree/flutter_directory_tree.dart' as tree;

part 'workspace_explorer_wide_file_splices.dart';
part 'workspace_explorer_parent_validation.dart';
part 'workspace_explorer_wide_root_files.dart';
part 'workspace_explorer_wide_mixed_root.dart';
part 'workspace_explorer_wide_root_layout.dart';

/// Incrementally flattens Alera's rooted, immutable native Explorer graph.
///
/// Cache row buffers per branch and optionally split large expanded branches
/// into bounded-depth child segments. Known structural and expansion edits
/// invalidate their old and new ancestor paths. Unknown edits, filtering,
/// non-rooted graphs and unsupported wide roots retain the reference traversal.
final class WorkspaceExplorerFlattenStrategy extends tree.FlattenStrategy {
  static const placeholderPrefix = '__alera_placeholder__:';
  static const _delegate = tree.DefaultFlattenStrategy();
  static const _minNodes = 256;
  static const _maxRootChildren = 2048;
  static const _minSegmentedRows = 2048;
  static const _minMediumRootChildren = 512;
  static const _minMediumRootNodes = 8192;

  static const _maxNestedDepth = 6;
  static const _maxNestedChildren = 512;
  static const _maxDirectFileEdits = 32;
  static const _maxDirectOverlayRows = 512;

  WorkspaceExplorerFlattenStrategy({
    this.segmentedRows = true,
    this.nestedBranches = true,
    this.wideFileSplices = true,
    this.multiFileSplices = true,
    this.batchParentValidation = true,
    this.indexedSameOrder = true,
    this.coldSameOrder = true,
    this.streamingBranchRows = true,
    this.wideRootFiles = true,
    this.wideMixedRoot = true,
    this.mixedRootSplices = true,
    this.wideMixedBranches = true,
    this.compactWideFileBlocks = true,
    this.compactWidePositionIndex = true,
    this.singlePathLookup = true,
    this.mediumMixedRoot = true,
    this.sparseWideBlocks = true,
    this.slotWideBlocks = true,
  });

  /// Retain the contiguous Phase 42 path for small lists and comparisons.
  final bool segmentedRows;

  /// Retain the root-only Phase 43 strategy for comparisons and fallback.
  final bool nestedBranches;

  /// Allow bounded length-changing edits to wide direct-file row buffers.
  final bool wideFileSplices;

  /// Detect separated edits without rebuilding the intervening rows.
  final bool multiFileSplices;

  /// Share ancestor validation and wide child-list membership checks
  /// within one publication; disable for comparison with Phase 46.
  final bool batchParentValidation;

  /// Reuse an already initialized direct-file row index for unchanged
  /// child buffers; disable for comparison with Phase 47.
  final bool indexedSameOrder;

  /// Reuse verified child positions for cold direct-file row updates.
  final bool coldSameOrder;

  /// Build complete branches in one ordered walk with depth-bounded
  /// traversal storage; disable for comparison with Phase 49.
  final bool streamingBranchRows;

  /// Use compact direct-file snapshots for very wide, hidden-root lists.
  final bool wideRootFiles;

  /// Retain bounded root-child blocks for wide mixed roots.
  final bool wideMixedRoot;

  /// Preserve stable root blocks across bounded structural edits.
  final bool mixedRootSplices;

  /// Reuse wide block snapshots inside expanded mixed directories.
  final bool wideMixedBranches;

  /// Store pure-file wide blocks without allocating per-child branches.
  final bool compactWideFileBlocks;

  /// Pack stable block keys and child offsets into integer slots.
  final bool compactWidePositionIndex;

  /// Route nested row lookups through one validated parent chain.
  final bool singlePathLookup;

  /// Use the bounded block layout for medium, populated mixed roots too.
  /// Keep small graphs and medium pure-file roots on their existing path.
  final bool mediumMixedRoot;

  /// Patch only dirty direct children of a retained validated wide block.
  final bool sparseWideBlocks;

  /// Reuse the wide layout's child slots instead of a second local ID map.
  final bool slotWideBlocks;

  tree.TreeData? _pendingData;
  Set<String>? _pendingChanges;
  tree.TreeData? _previousData;
  // A tracked view is a revision token, not a frozen membership set.
  // Ordinary callers continue to use an independent set snapshot.
  Set<String> _previousExpanded = const {};

  Set<String> _rememberExpanded(Set<String> ids) =>
      ids is tree.ExpansionChangeView ? ids : Set<String>.of(ids);

  Iterable<String>? _expandedChanges(Set<String> ids) {
    final old = _previousExpanded;
    if (old is tree.ExpansionChangeView) {
      return ids is tree.ExpansionChangeView ? ids.changesSince(old) : null;
    }
    return _compareExpanded(old, ids);
  }

  static Iterable<String> _compareExpanded(
    Set<String> old,
    Set<String> next,
  ) sync* {
    for (final id in old) {
      if (!next.contains(id)) yield id;
    }
    for (final id in next) {
      if (!old.contains(id)) yield id;
    }
  }

  Map<String, _VisibleBranch> _branches = const {};
  List<String> _previousOrder = const [];
  List<tree.VisibleNode>? _previousRows;

  /// A complete set of changed or removed graph IDs, relative to the last
  /// published data. Null explicitly means that full invalidation is needed.
  void prepareUpdate(tree.TreeData next, Set<String>? changedIds) {
    _pendingData = next;
    _pendingChanges = changedIds;
  }

  @override
  List<tree.VisibleNode> flatten({
    required tree.TreeData data,
    required Set<String> expandedIds,
    String? filterQuery,
  }) {
    final previous = _previousData;
    var changed = identical(data, previous)
        ? const <String>{}
        : identical(data, _pendingData)
        ? _pendingChanges
        : null;
    _pendingData = null;
    _pendingChanges = null;
    final expansionChanges = _expandedChanges(expandedIds);
    // A live tracked set cannot reconstruct an expired prior membership.
    // Disable all reuse and build from the authoritative current graph.
    if (expansionChanges == null) changed = null;

    List<tree.VisibleNode> fallback() {
      _previousData = null;
      _previousExpanded = const {};
      _branches = const {};
      _previousOrder = const [];
      _previousRows = null;
      return UnmodifiableListView(
        _delegate
            .flatten(
              data: data,
              expandedIds: expandedIds,
              filterQuery: filterQuery,
            )
            .where((node) => !node.id.startsWith(placeholderPrefix))
            .toList(growable: false),
      );
    }

    final root = data.nodes[data.visibleRootId];
    if ((filterQuery?.trim().isNotEmpty ?? false) ||
        !data.omitContainerRowAtRoot ||
        data.rootId != data.visibleRootId ||
        root == null ||
        root.id != data.rootId ||
        root.type != tree.NodeType.root ||
        root.parentId.isNotEmpty ||
        data.nodes.length < _minNodes) {
      return fallback();
    }

    final wide = root.childIds.length > _maxRootChildren;
    final medium =
        !wide &&
        mediumMixedRoot &&
        wideMixedRoot &&
        segmentedRows &&
        nestedBranches &&
        root.childIds.length >= _minMediumRootChildren &&
        data.nodes.length >= _minMediumRootNodes &&
        (_previousRows is _WideMixedRootRows ||
            root.childIds.any(
              (id) => data.nodes[id]?.type == tree.NodeType.folder,
            ));
    if (wide || medium) {
      if ((!wideRootFiles && !wideMixedRoot) ||
          !segmentedRows ||
          !nestedBranches) {
        return fallback();
      }
      final old = _previousRows;
      final oldRoot = previous?.nodes[previous.rootId];
      final reusable =
          old is _WideRootFileRows &&
          oldRoot != null &&
          previous!.rootId == data.rootId &&
          changed != null;
      final fileRows = wide && wideRootFiles && old is! _WideMixedRootRows
          ? _buildWideRootFiles(
              data,
              root,
              old: reusable ? old : null,
              oldRoot: reusable ? oldRoot : null,
              changed: reusable ? changed : null,
            )
          : null;
      final rows =
          fileRows ??
          (wideMixedRoot &&
                  (medium ||
                      old is _WideMixedRootRows ||
                      root.childIds.any(
                        (id) => data.nodes[id]?.type == tree.NodeType.folder,
                      ))
              ? _buildWideMixedRoot(
                  data,
                  root,
                  expandedIds,
                  expansionChanges: expansionChanges ?? const [],
                  previous: previous,
                  changed: changed,
                )
              : null);
      if (rows == null) return fallback();
      _previousData = data;
      _previousExpanded = rows is _WideMixedRootRows
          ? _rememberExpanded(expandedIds)
          : const {};
      _branches = const {};
      _previousOrder = const [];
      _previousRows = rows;
      return rows;
    }

    final rootChildren = root.childIds.toSet();
    if (rootChildren.length != root.childIds.length) return fallback();

    final dirty = <String>{};
    final canReuse =
        previous != null &&
        changed != null &&
        previous.rootId == data.rootId &&
        _previousRows != null &&
        _previousRows is! _WideRootFileRows &&
        _previousRows is! _WideMixedRootRows;
    _PendingChildLinks? verifiedLinks;
    if (canReuse) {
      final oldRoot = previous.nodes[previous.rootId]!;
      final oldChildren =
          batchParentValidation && identical(oldRoot.childIds, root.childIds)
          ? rootChildren
          : oldRoot.childIds.toSet();
      final links = batchParentValidation
          ? _PendingChildLinks(
              verifyCached: indexedSameOrder
                  ? (parentId, children, ids) => _verifyCachedChildLinks(
                      previous,
                      parentId,
                      children,
                      ids,
                    )
                  : null,
              collectPositions: indexedSameOrder && coldSameOrder
                  ? (parentId, children) {
                      final rows = _cachedDirectFileRows(
                        previous,
                        parentId,
                        children,
                      );
                      return rows is _DirectFileRows && !rows._hasIndex;
                    }
                  : null,
            )
          : null;
      final oldValidator = links == null
          ? null
          : _BranchInvalidation(previous, oldChildren.contains, dirty, links);
      final newValidator = links == null
          ? null
          : identical(data, previous)
          ? oldValidator
          : _BranchInvalidation(data, rootChildren.contains, dirty, links);
      bool mark(String id) {
        if (oldValidator == null || newValidator == null) {
          return _markBranch(previous, oldChildren, id, dirty) &&
              _markBranch(data, rootChildren, id, dirty);
        }
        return oldValidator.mark(id) &&
            (identical(oldValidator, newValidator) || newValidator.mark(id));
      }

      for (final id in changed) {
        if (!mark(id)) return fallback();
      }
      for (final id in expansionChanges!) {
        if (!mark(id)) return fallback();
      }
      // Ancestor walks can share provisional results, but no cached row
      // may be reused until every requested wide child edge is verified.
      if (links != null && !links.verify()) return fallback();
      verifiedLinks = links;
    }

    final nextBranches = <String, _VisibleBranch>{};
    var sameRows = canReuse && _previousOrder.length == root.childIds.length;
    var index = 0;
    var totalRows = 0;
    var nonemptyBranches = 0;
    for (final id in root.childIds) {
      final old = canReuse ? _branches[id] : null;
      final branch = _buildBranch(
        data,
        expandedIds,
        id,
        data.rootId,
        0,
        previous: canReuse ? previous : null,
        old: old,
        dirty: dirty,
        verifiedLinks: verifiedLinks,
      );
      if (branch == null) return fallback();
      nextBranches[id] = branch;
      totalRows += branch.rows.length;
      if (branch.rows.isNotEmpty) nonemptyBranches++;
      if (sameRows &&
          (_previousOrder[index] != id || !identical(branch, old))) {
        sameRows = false;
      }
      index++;
    }

    final rows = sameRows
        ? _previousRows!
        : segmentedRows &&
              totalRows >= _minSegmentedRows &&
              (nonemptyBranches > 1 ||
                  nextBranches.values.any(
                    (b) => b.rows is tree.IndexedVisibleRows,
                  ))
        ? _SegmentedVisibleRows(
            nextBranches,
            parentId: data.rootId,
            singlePathLookup: singlePathLookup,
          )
        : UnmodifiableListView<tree.VisibleNode>([
            for (final branch in nextBranches.values) ...branch.rows,
          ]);
    _previousData = data;
    _previousExpanded = _rememberExpanded(expandedIds);
    _branches = nextBranches;
    _previousOrder = List<String>.of(root.childIds);
    _previousRows = rows;
    return rows;
  }

  /// Reuse membership evidence from a previously validated indexed
  /// branch only when its exact immutable child buffer is still in use.
  /// Never initialize a cold full-row index just to validate membership.
  bool? _verifyCachedChildLinks(
    tree.TreeData previous,
    String parentId,
    List<String> children,
    Set<String> ids,
  ) {
    final rows = _cachedBranch(previous, parentId, children)?.rows;
    if (wideMixedBranches &&
        rows is _WideMixedRootRows &&
        identical(rows.layout.ids, children)) {
      return ids.every(rows.layout.contains);
    }
    final tree.IndexedVisibleRows indexed;
    if (rows is _DirectFileRows && rows._hasIndex) {
      indexed = rows;
    } else if (rows is _SplicedFileRows && rows._hasIndex) {
      indexed = rows;
    } else {
      return null;
    }
    if (indexed.length != children.length + 1 || indexed.first.id != parentId) {
      return null;
    }
    for (final id in ids) {
      final index = indexed.indexOfVisibleNode(id, previous);
      if (index <= 0 ||
          index >= indexed.length ||
          indexed[index].id != id ||
          children[index - 1] != id) {
        return false;
      }
    }
    return true;
  }

  /// Find the exact previously validated direct-file row buffer without
  /// forcing either a cold index or a scan of the child list.
  tree.IndexedVisibleRows? _cachedDirectFileRows(
    tree.TreeData previous,
    String parentId,
    List<String> children,
  ) {
    final rows = _cachedBranch(previous, parentId, children)?.rows;
    if (rows is! _DirectFileRows && rows is! _SplicedFileRows) return null;
    final indexed = rows as tree.IndexedVisibleRows;
    if (indexed.length != children.length + 1 || indexed.first.id != parentId) {
      return null;
    }
    return indexed;
  }

  _VisibleBranch? _cachedBranch(
    tree.TreeData previous,
    String parentId,
    List<String> children,
  ) {
    final parent = previous.nodes[parentId];
    if (parent == null || !identical(parent.childIds, children)) return null;

    final path = <String>[];
    var current = parentId;
    while (current != previous.rootId) {
      if (path.length > _maxNestedDepth) return null;
      final node = previous.nodes[current];
      if (node == null || node.id != current) return null;
      path.add(current);
      current = node.parentId;
    }
    if (path.isEmpty) return null;

    final rootRows = _previousRows;
    var branch = rootRows is _WideMixedRootRows
        ? rootRows.branchFor(path.last)
        : _branches[path.last];
    for (var i = path.length - 2; i >= 0 && branch != null; i--) {
      final rows = branch.rows;
      branch = rows is _WideMixedRootRows
          ? rows.branchFor(path[i])
          : branch.children?[path[i]];
    }
    return branch;
  }

  // Verify the parent chain against the actual child links before using it
  // to invalidate a cached branch. Absent IDs on one side are normal for
  // additions/removals. Broken or ambiguous topology uses full traversal.
  static bool _markBranch(
    tree.TreeData data,
    Set<String> rootChildren,
    String id,
    Set<String> dirty,
  ) {
    if (id == data.rootId || !data.nodes.containsKey(id)) return true;
    var current = id;
    final seen = <String>{};
    while (seen.add(current)) {
      final node = data.nodes[current];
      if (node == null || node.id != current) return false;
      dirty.add(current);
      if (node.parentId == data.rootId) {
        if (!rootChildren.contains(current)) return false;
        return true;
      }
      final parent = data.nodes[node.parentId];
      if (parent == null || !parent.childIds.contains(current)) return false;
      current = node.parentId;
    }
    return false;
  }

  _VisibleBranch? _buildBranch(
    tree.TreeData data,
    Set<String> expandedIds,
    String id,
    String parentId,
    int depth, {
    required tree.TreeData? previous,
    required _VisibleBranch? old,
    required Set<String> dirty,
    required _PendingChildLinks? verifiedLinks,
  }) {
    // A collapsed unchanged node cannot expose edited hidden descendants.
    if (old != null &&
        (!dirty.contains(id) ||
            (old.rows.length <= 1 &&
                !expandedIds.contains(id) &&
                identical(previous!.nodes[id], data.nodes[id])))) {
      return old;
    }

    final node = data.nodes[id];
    if (node == null || node.id != id || node.parentId != parentId) {
      return null;
    }
    final expanded =
        node.type != tree.NodeType.file &&
        node.childIds.isNotEmpty &&
        expandedIds.contains(id);
    final canNest =
        segmentedRows &&
        nestedBranches &&
        expanded &&
        !id.startsWith(placeholderPrefix);

    // Retain the same-position overlay for direct-file snapshots. For
    // length changes (or an existing piece snapshot), try a bounded splice
    // against the verified previous order before the full traversal.
    final oldRows = old?.rows;
    if (canNest &&
        previous != null &&
        oldRows is tree.IndexedVisibleRows &&
        (oldRows is _DirectFileRows || oldRows is _SplicedFileRows)) {
      final previousNode = previous.nodes[id];
      if (previousNode != null) {
        final patched = _tryPatchFileRows(
          oldRows,
          previousNode,
          node,
          depth,
          data,
          dirty,
          verifiedPositions:
              indexedSameOrder &&
                  coldSameOrder &&
                  identical(previousNode.childIds, node.childIds)
              ? verifiedLinks?.positionsFor(node.childIds)
              : null,
        );
        if (patched != null) {
          return identical(patched, oldRows) ? old : _VisibleBranch(patched);
        }
      }
    }

    if (wideMixedBranches &&
        canNest &&
        streamingBranchRows &&
        depth < _maxNestedDepth &&
        node.type == tree.NodeType.folder &&
        node.childIds.length > _maxRootChildren) {
      final wide = _buildWideNestedDirectory(
        data,
        expandedIds,
        node,
        depth,
        previous: previous,
        old: old,
        dirty: dirty,
        verifiedLinks: verifiedLinks,
      );
      if (wide != null) return wide;
    }

    // Split a directory with expanded child folders. Each child owns its
    // own row buffer, and nested segments do not concatenate descendants.
    // Bound recursion and fan-out; wide flat folders use the path above.
    if (canNest &&
        depth < _maxNestedDepth &&
        node.childIds.length <= _maxNestedChildren &&
        (old?.children != null ||
            node.childIds.any((childId) {
              if (!expandedIds.contains(childId)) return false;
              final child = data.nodes[childId];
              return child != null &&
                  child.type != tree.NodeType.file &&
                  child.childIds.isNotEmpty;
            }))) {
      final children = <String, _VisibleBranch>{};
      final oldChildren = old?.children;
      var unchanged =
          wideMixedBranches &&
          oldChildren != null &&
          identical(previous?.nodes[id], node) &&
          oldChildren.length == node.childIds.length;
      for (final childId in node.childIds) {
        if (children.containsKey(childId)) return null;
        final child = _buildBranch(
          data,
          expandedIds,
          childId,
          id,
          depth + 1,
          previous: previous,
          old: oldChildren?[childId],
          dirty: dirty,
          verifiedLinks: verifiedLinks,
        );
        if (child == null) return null;
        children[childId] = child;
        unchanged = unchanged && identical(child, oldChildren?[childId]);
      }
      if (unchanged) return old;
      return _VisibleBranch(
        _SegmentedVisibleRows(
          children,
          parentId: id,
          singlePathLookup: singlePathLookup,
          prefix: [_row(node, depth)],
        ),
        children: children,
      );
    }

    if (streamingBranchRows) {
      return _flattenBranchStreaming(
        data,
        expandedIds,
        node,
        depth,
        expanded: expanded,
        directFileCandidate:
            canNest && node.childIds.length + 1 >= _minSegmentedRows,
      );
    }
    final rows = _flattenBranch(data, expandedIds, id, parentId, depth);
    if (rows == null) return null;
    // The reference walk already validated parent links and uniqueness.
    // Enable a sparse direct-file overlay only for an exact, simple shape.
    if (canNest &&
        rows.length >= _minSegmentedRows &&
        rows.length == node.childIds.length + 1 &&
        rows.first.id == id) {
      var directFiles = true;
      for (var i = 1; i < rows.length; i++) {
        final row = rows[i];
        if (row.id != node.childIds[i - 1] ||
            row.depth != depth + 1 ||
            row.type != tree.NodeType.file ||
            row.hasChildren) {
          directFiles = false;
          break;
        }
      }
      if (directFiles) return _VisibleBranch(_DirectFileRows(rows));
    }
    return _VisibleBranch(rows);
  }

  /// The same immutable row storage serves expanded folders and the
  /// hidden-root file view. The latter keeps its header private.
  tree.IndexedVisibleRows? _tryPatchFileRows(
    tree.IndexedVisibleRows old,
    tree.TreeNode previous,
    tree.TreeNode next,
    int depth,
    tree.TreeData data,
    Set<String> dirty, {
    Map<String, int>? verifiedPositions,
  }) {
    if (old is _DirectFileRows &&
        previous.childIds.length == next.childIds.length) {
      return _patchDirectFiles(
            old,
            previous,
            next,
            depth,
            data,
            dirty,
            indexedSameOrder: indexedSameOrder,
            verifiedPositions: verifiedPositions,
          ) ??
          (wideFileSplices && multiFileSplices
              ? _trySpliceWideFiles(
                  old,
                  previous,
                  next,
                  depth,
                  data,
                  dirty,
                  multiFileSplices: true,
                  separatedOnly: true,
                )
              : null);
    }
    return wideFileSplices
        ? _trySpliceWideFiles(
            old,
            previous,
            next,
            depth,
            data,
            dirty,
            multiFileSplices: multiFileSplices,
          )
        : null;
  }

  /// Cold pure-file lists are built in one pass, without an extra type
  /// probe. On the first mixed child, retain the already validated file
  /// rows and promote the directory to the shared wide block layout.
  _VisibleBranch? _buildWideNestedDirectory(
    tree.TreeData data,
    Set<String> expandedIds,
    tree.TreeNode node,
    int depth, {
    required tree.TreeData? previous,
    required _VisibleBranch? old,
    required Set<String> dirty,
    required _PendingChildLinks? verifiedLinks,
  }) {
    final rows = old?.rows;
    final prior =
        rows is _WideMixedRootRows &&
            rows.header != null &&
            rows.header!.depth == depth
        ? rows
        : null;
    final header = prior != null && identical(previous?.nodes[node.id], node)
        ? prior.header!
        : _row(node, depth);
    final prefixRows = <tree.VisibleNode>[header];
    if (prior == null) {
      final seen = <String>{node.id};
      for (final id in node.childIds) {
        final child = data.nodes[id];
        if (child == null ||
            child.id != id ||
            child.parentId != node.id ||
            child.type == tree.NodeType.root ||
            id.startsWith(placeholderPrefix) ||
            !seen.add(id)) {
          return null;
        }
        if (child.type != tree.NodeType.file) break;
        if (child.childIds.isNotEmpty) return null;
        prefixRows.add(_row(child, depth + 1));
      }
      if (prefixRows.length == node.childIds.length + 1) {
        return _VisibleBranch(_DirectFileRows(prefixRows));
      }
    }

    final sameOrder =
        prior != null && identical(prior.layout.ids, node.childIds);
    final layout = sameOrder
        ? prior.layout
        : (mixedRootSplices
                  ? prior?.layout.splice(node.childIds, node.id)
                  : null) ??
              _WideRootLayout.full(
                node.childIds,
                node.id,
                compact: compactWidePositionIndex,
              );
    if (layout == null) return null;
    final result = _buildWideChildBlocks(
      data,
      node,
      expandedIds,
      layout,
      previous: previous,
      old: prior,
      dirty: dirty,
      verifiedLinks: verifiedLinks,
      childDepth: depth + 1,
      header: header,
      prefixRows: prior == null ? prefixRows : const [],
    );
    if (result == null) return null;
    return identical(result, rows) ? old : _VisibleBranch(result);
  }

  _WideMixedRootRows? _buildWideMixedRoot(
    tree.TreeData data,
    tree.TreeNode root,
    Set<String> expandedIds, {
    required Iterable<String> expansionChanges,
    required tree.TreeData? previous,
    required Set<String>? changed,
  }) {
    final cached = _previousRows;
    final old =
        cached is _WideMixedRootRows &&
            previous != null &&
            previous.rootId == root.id &&
            changed != null
        ? cached
        : null;
    final sameOrder = old != null && identical(old.layout.ids, root.childIds);
    final layout = sameOrder
        ? old.layout
        : (mixedRootSplices
                  ? old?.layout.splice(root.childIds, root.id)
                  : null) ??
              _WideRootLayout.full(
                root.childIds,
                root.id,
                compact: compactWidePositionIndex,
              );
    if (layout == null) return null;
    final dirty = <String>{};
    _PendingChildLinks? links;
    if (old != null) {
      links = wideMixedBranches && indexedSameOrder
          ? _PendingChildLinks(
              verifyCached: (parentId, children, ids) =>
                  _verifyCachedChildLinks(previous!, parentId, children, ids),
            )
          : _PendingChildLinks();
      final before = _BranchInvalidation(
        previous!,
        old.layout.contains,
        dirty,
        links,
      );
      final after = identical(previous, data)
          ? before
          : _BranchInvalidation(data, layout.contains, dirty, links);
      bool mark(String id) => before.mark(id) && after.mark(id);
      for (final id in changed!) {
        if (!mark(id)) return null;
      }
      for (final id in expansionChanges) {
        if (!mark(id)) return null;
      }
      if (!links.verify()) return null;
    }

    return _buildWideChildBlocks(
      data,
      root,
      expandedIds,
      layout,
      previous: previous,
      old: old,
      dirty: dirty,
      verifiedLinks: links,
      childDepth: 0,
      header: null,
    );
  }

  _WideMixedRootRows? _buildWideChildBlocks(
    tree.TreeData data,
    tree.TreeNode root,
    Set<String> expandedIds,
    _WideRootLayout layout, {
    required tree.TreeData? previous,
    required _WideMixedRootRows? old,
    required Set<String> dirty,
    required _PendingChildLinks? verifiedLinks,
    required int childDepth,
    required tree.VisibleNode? header,
    List<tree.VisibleNode> prefixRows = const [],
  }) {
    final sameOrder = old != null && identical(layout, old.layout);
    final dirtyBlocks = <int>{};
    final dirtySlots = sparseWideBlocks ? <int, List<int>>{} : null;
    for (final id in dirty) {
      final slot = layout.locate(id);
      if (slot == null) continue;
      final block = _wideBlockOf(slot);
      dirtyBlocks.add(block);
      if (dirtySlots != null) {
        (dirtySlots[block] ??= []).add(_wideOffsetOf(slot));
      }
    }
    if (sameOrder && dirtyBlocks.isEmpty && identical(header, old.header)) {
      return old;
    }

    final reuseOrder = sameOrder && slotWideBlocks;
    final blocks = reuseOrder
        ? List<_WideRootBlock>.of(old.blocks)
        : <_WideRootBlock>[];
    final sameLineage = old != null && layout.sharesKeysWith(old.layout);
    void putBlock(int index, _WideRootBlock block) {
      if (reuseOrder) {
        blocks[index] = block;
      } else {
        blocks.add(block);
      }
    }

    final indexes = reuseOrder
        ? dirtyBlocks
        : Iterable<int>.generate(layout.ranges.length);
    for (final blockIndex in indexes) {
      final range = layout.ranges[blockIndex];
      final oldIndex = reuseOrder
          ? blockIndex
          : sameLineage
          ? old.layout.indexOfKey(range.key)
          : null;
      final priorBlock = oldIndex == null ? null : old!.blocks[oldIndex];
      if (priorBlock != null && !dirtyBlocks.contains(blockIndex)) {
        putBlock(blockIndex, priorBlock);
        continue;
      }
      if (compactWideFileBlocks) {
        // A retained key represents the same complete ordered child run.
        // The ancestor validator has already proved every dirty edge.
        // Promotions, demotions and unverified/new ranges use the full builder.
        if (priorBlock != null && dirtySlots != null && previous != null) {
          final patched = _patchRetainedWideBlock(
            data,
            root,
            expandedIds,
            range,
            priorBlock,
            dirtySlots[blockIndex]!,
            previous: previous,
            dirty: dirty,
            verifiedLinks: verifiedLinks,
            childDepth: childDepth,
          );
          if (patched != null) {
            putBlock(blockIndex, patched);
            continue;
          }
        }
        final block = _buildCompactWideBlock(
          data,
          root,
          expandedIds,
          range,
          previous: previous,
          old: old,
          priorBlock: priorBlock,
          dirty: dirty,
          verifiedLinks: verifiedLinks,
          childDepth: childDepth,
          prefixRows: prefixRows,
        );
        if (block == null) return null;
        putBlock(blockIndex, block);
        continue;
      }
      final branches = <String, _VisibleBranch>{};
      var unchanged = priorBlock != null;
      for (var i = range.start; i < range.end; i++) {
        final id = root.childIds[i];
        if (i + 1 < prefixRows.length) {
          branches[id] = _VisibleBranch([prefixRows[i + 1]]);
          unchanged = false;
          continue;
        }
        final node = data.nodes[id];
        if (node == null ||
            node.id != id ||
            node.parentId != root.id ||
            node.type == tree.NodeType.root ||
            (node.type == tree.NodeType.file && node.childIds.isNotEmpty)) {
          return null;
        }
        final prior = old?.branchFor(id);
        final branch = _buildBranch(
          data,
          expandedIds,
          id,
          root.id,
          childDepth,
          previous: old == null ? null : previous,
          old: prior,
          dirty: dirty,
          verifiedLinks: verifiedLinks,
        );
        if (branch == null) return null;
        branches[id] = branch;
        unchanged = unchanged && identical(prior, branch);
      }
      putBlock(
        blockIndex,
        unchanged
            ? priorBlock!
            : _WideRootBlock(
                branches,
                root.id,
                singlePathLookup: singlePathLookup,
              ),
      );
    }
    if (sameOrder &&
        identical(header, old.header) &&
        dirtyBlocks.every((i) => identical(blocks[i], old.blocks[i]))) {
      return old;
    }
    return _WideMixedRootRows(
      root.id,
      layout,
      blocks,
      header: header,
      singlePathLookup: singlePathLookup,
      sharedEnds:
          reuseOrder &&
              (header == null) == (old.header == null) &&
              dirtyBlocks.every(
                (i) => blocks[i].rows.length == old.blocks[i].rows.length,
              )
          ? old._storage._ends
          : null,
    );
  }

  _WideRootBlock? _patchRetainedWideBlock(
    tree.TreeData data,
    tree.TreeNode parent,
    Set<String> expandedIds,
    _WideRootRange range,
    _WideRootBlock prior,
    List<int> offsets, {
    required tree.TreeData previous,
    required Set<String> dirty,
    required _PendingChildLinks? verifiedLinks,
    required int childDepth,
  }) {
    final oldBranches = prior.branches;
    List<tree.VisibleNode>? files;
    Map<String, _VisibleBranch>? branches;
    Map<int, _VisibleBranch>? slots;

    void replaceBranch(String id, int offset, _VisibleBranch branch) {
      if (prior.slotRows != null) {
        (slots ??= {})[offset] = branch;
      } else {
        (branches ??= Map.of(oldBranches!))[id] = branch;
      }
    }

    for (final offset in offsets) {
      final index = range.start + offset;
      if (index >= range.end) return null;
      final id = parent.childIds[index];
      final node = data.nodes[id];
      if (node == null ||
          node.id != id ||
          node.parentId != parent.id ||
          node.type == tree.NodeType.root ||
          (node.type == tree.NodeType.file && node.childIds.isNotEmpty)) {
        return null;
      }
      final oldBranch = prior.branchAt(id, offset);
      final oldRow = prior.compact
          ? prior.rows[offset]
          : oldBranch?.rows.firstOrNull;
      // A type transition can change the compact/general representation.
      // Preserve both promotion and demotion through the full builder.
      if (oldRow == null || oldRow.id != id || oldRow.type != node.type) {
        return null;
      }
      if (node.type == tree.NodeType.file) {
        if (identical(previous.nodes[id], node)) continue;
        final row = _row(node, childDepth);
        if (prior.compact) {
          (files ??= List.of(prior.rows))[offset] = row;
        } else {
          replaceBranch(id, offset, _VisibleBranch([row]));
        }
        continue;
      }
      if (oldBranch == null) return null;
      final branch = _buildBranch(
        data,
        expandedIds,
        id,
        parent.id,
        childDepth,
        previous: previous,
        old: oldBranch,
        dirty: dirty,
        verifiedLinks: verifiedLinks,
      );
      if (branch == null) return null;
      if (!identical(branch, oldBranch)) {
        replaceBranch(id, offset, branch);
      }
    }
    if (files != null) return _WideRootBlock.files(files);
    if (slots != null) {
      return _WideRootBlock.slots(prior.slotRows!.withEdits(slots!));
    }
    if (branches != null) {
      return _WideRootBlock(
        branches!,
        parent.id,
        singlePathLookup: singlePathLookup,
      );
    }
    return prior;
  }

  _WideRootBlock? _buildCompactWideBlock(
    tree.TreeData data,
    tree.TreeNode parent,
    Set<String> expandedIds,
    _WideRootRange range, {
    required tree.TreeData? previous,
    required _WideMixedRootRows? old,
    required _WideRootBlock? priorBlock,
    required Set<String> dirty,
    required _PendingChildLinks? verifiedLinks,
    required int childDepth,
    required List<tree.VisibleNode> prefixRows,
  }) {
    List<tree.VisibleNode>? files = [];
    Map<String, _VisibleBranch>? branches;
    var unchanged = priorBlock != null;

    void addFile(tree.VisibleNode row, _VisibleBranch? prior) {
      final compact = files;
      if (compact != null) {
        compact.add(row);
      } else {
        branches![row.id] =
            prior != null &&
                prior.rows.length == 1 &&
                identical(prior.rows.first, row)
            ? prior
            : _VisibleBranch([row]);
      }
    }

    for (var i = range.start; i < range.end; i++) {
      final id = parent.childIds[i];
      if (i + 1 < prefixRows.length) {
        addFile(prefixRows[i + 1], null);
        unchanged = false;
        continue;
      }
      final node = data.nodes[id];
      if (node == null ||
          node.id != id ||
          node.parentId != parent.id ||
          node.type == tree.NodeType.root ||
          (node.type == tree.NodeType.file && node.childIds.isNotEmpty)) {
        return null;
      }

      // A retained range has exactly the same local child slots. A new
      // range may contain shifted children, resolved through the old layout.
      final oldSlot = priorBlock == null ? old?.layout.locate(id) : null;
      final oldBlock =
          priorBlock ??
          (oldSlot == null ? null : old!.blocks[_wideBlockOf(oldSlot)]);
      final prior = oldBlock?.branchAt(
        id,
        priorBlock != null ? i - range.start : _wideOffsetOf(oldSlot!),
      );
      if (node.type == tree.NodeType.file) {
        final tree.VisibleNode? priorRow;
        if (oldBlock != null && oldBlock.compact) {
          final offset = priorBlock != null
              ? i - range.start
              : _wideOffsetOf(oldSlot!);
          priorRow = oldBlock.rows[offset];
        } else {
          priorRow =
              prior != null &&
                  prior.rows.length == 1 &&
                  prior.rows.first.type == tree.NodeType.file
              ? prior.rows.first
              : null;
        }
        final row =
            priorRow != null &&
                (!dirty.contains(id) || identical(previous?.nodes[id], node))
            ? priorRow
            : _row(node, childDepth);
        addFile(row, prior);
        unchanged = unchanged && identical(row, priorRow);
        continue;
      }

      // Promote only this block when a folder is encountered. Already
      // constructed leaf rows retain their identity during promotion.
      if (files != null) {
        branches = {
          for (final row in files) row.id: _VisibleBranch([row]),
        };
        files = null;
      }
      final branch = _buildBranch(
        data,
        expandedIds,
        id,
        parent.id,
        childDepth,
        previous: old == null ? null : previous,
        old: prior,
        dirty: dirty,
        verifiedLinks: verifiedLinks,
      );
      if (branch == null) return null;
      branches![id] = branch;
      unchanged = unchanged && identical(prior, branch);
    }

    if (unchanged) return priorBlock;
    return files != null
        ? _WideRootBlock.files(files)
        : _WideRootBlock(
            branches!,
            parent.id,
            singlePathLookup: singlePathLookup,
            slotIndexed: slotWideBlocks,
          );
  }

  _WideRootFileRows? _buildWideRootFiles(
    tree.TreeData data,
    tree.TreeNode root, {
    required _WideRootFileRows? old,
    required tree.TreeNode? oldRoot,
    required Set<String>? changed,
  }) {
    if (old != null && oldRoot != null && changed != null) {
      // This representation has no visible folder descendants. Only the
      // authoritative root order and changed direct rows affect it.
      // Changes to detached nodes and expansion IDs cannot expose rows.
      if (identical(oldRoot, root) && changed.isEmpty) return old;
      final full = old._full;
      Map<String, int>? positions;
      if (indexedSameOrder &&
          coldSameOrder &&
          full is _DirectFileRows &&
          !full._hasIndex &&
          identical(oldRoot.childIds, root.childIds)) {
        // Reuse the cold positional path without a full membership index.
        final pending = Set<String>.of(changed)..remove(root.id);
        positions = <String, int>{};
        for (var i = 0; i < root.childIds.length && pending.isNotEmpty; i++) {
          final id = root.childIds[i];
          if (pending.remove(id)) positions[id] = i;
        }
      }
      final patched = _tryPatchFileRows(
        full,
        oldRoot,
        root,
        -1,
        data,
        changed,
        verifiedPositions: positions,
      );
      if (patched != null) {
        return identical(patched, full) ? old : _WideRootFileRows(patched);
      }
    }

    // Validate and build a compact base in one pass. Do not allocate one
    // branch per root child or force a lazy ID index during construction.
    final seen = <String>{root.id};
    final rows = <tree.VisibleNode>[_row(root, -1)];
    for (final id in root.childIds) {
      final node = data.nodes[id];
      if (node == null ||
          node.id != id ||
          node.parentId != root.id ||
          node.type != tree.NodeType.file ||
          node.childIds.isNotEmpty ||
          id.startsWith(placeholderPrefix) ||
          !seen.add(id)) {
        return null;
      }
      rows.add(_row(node, 0));
    }
    return _WideRootFileRows(_DirectFileRows(rows));
  }

  static _DirectFileRows? _patchDirectFiles(
    _DirectFileRows old,
    tree.TreeNode previous,
    tree.TreeNode next,
    int depth,
    tree.TreeData data,
    Set<String> dirty, {
    required bool indexedSameOrder,
    required Map<String, int>? verifiedPositions,
  }) {
    if (previous.childIds.length != next.childIds.length ||
        old.length != next.childIds.length + 1 ||
        old.first.id != next.id ||
        old.first.depth != depth) {
      return null;
    }
    final edits = <int, tree.VisibleNode>{};
    if (!identical(previous, next)) edits[0] = _row(next, depth);
    bool patchAt(int index, String id) {
      if (edits.length >= _maxDirectFileEdits) return false;
      final node = data.nodes[id];
      if (node == null ||
          node.id != id ||
          node.parentId != next.id ||
          node.type != tree.NodeType.file ||
          node.childIds.isNotEmpty ||
          id.startsWith(placeholderPrefix)) {
        return false;
      }
      edits[index] = _row(node, depth + 1);
      return true;
    }

    if (indexedSameOrder &&
        identical(previous.childIds, next.childIds) &&
        old._hasIndex) {
      // The validated old snapshot already covers exactly these child IDs.
      // Visit only dirty IDs and verify the indexed slot before replacing it.
      for (final id in dirty) {
        final index = old.indexOfVisibleNode(id, data);
        if (index <= 0) continue;
        if (index >= old.length ||
            old[index].id != id ||
            next.childIds[index - 1] != id ||
            !patchAt(index, id)) {
          return null;
        }
      }
    } else if (verifiedPositions != null &&
        identical(previous.childIds, next.childIds)) {
      // The batch validator already visited every requested direct edge
      // of this immutable child list. No cold full-row index is needed.
      for (final entry in verifiedPositions.entries) {
        final index = entry.value + 1;
        if (index <= 0 ||
            index >= old.length ||
            old[index].id != entry.key ||
            !dirty.contains(entry.key) ||
            !patchAt(index, entry.key)) {
          return null;
        }
      }
    } else {
      final addedIds = <String>{};
      for (var i = 0; i < next.childIds.length; i++) {
        final id = next.childIds[i];
        final oldId = previous.childIds[i];
        if (id == oldId && !dirty.contains(id)) continue;
        // Reorderings of retained IDs, duplicates, and non-file entries use
        // the full validated traversal rather than risking an ambiguous index.
        if (id != oldId &&
            (old.indexOfVisibleNode(id, data) >= 0 || !addedIds.add(id))) {
          return null;
        }
        if (!patchAt(i + 1, id)) return null;
      }
    }
    if (edits.isEmpty) return old;
    return old.withEdits(edits, _maxDirectOverlayRows);
  }

  static tree.VisibleNode _row(tree.TreeNode node, int depth) =>
      tree.VisibleNode(
        id: node.id,
        depth: depth,
        name: node.name,
        type: node.type,
        hasChildren: node.childIds.isNotEmpty,
        virtualPath: node.virtualPath,
        entryId: node.entryId,
        isVirtual: node.isVirtual,
        sourcePath: node.sourcePath,
        origin: node.origin,
      );

  /// Walk a validated branch root's children in their original order.
  /// Retain only suspended ancestor cursors, rather than pushing a
  /// record for every pending sibling. Detect the direct-file shape
  /// during the same walk instead of scanning its completed rows again.
  static _VisibleBranch? _flattenBranchStreaming(
    tree.TreeData data,
    Set<String> expandedIds,
    tree.TreeNode branch,
    int startDepth, {
    required bool expanded,
    required bool directFileCandidate,
  }) {
    final rows = <tree.VisibleNode>[];
    if (!branch.id.startsWith(placeholderPrefix)) {
      rows.add(_row(branch, startDepth));
    }
    if (!expanded) return _VisibleBranch(rows);

    final seen = <String>{branch.id};
    final ancestors = <(tree.TreeNode, int, int)>[];
    var parent = branch;
    var depth = startDepth + 1;
    var cursor = 0;
    var directFiles = directFileCandidate;
    while (true) {
      final children = parent.childIds;
      if (cursor == children.length) {
        if (ancestors.isEmpty) break;
        (parent, depth, cursor) = ancestors.removeLast();
        continue;
      }
      final id = children[cursor++];
      final node = data.nodes[id];
      if (node == null ||
          node.id != id ||
          node.parentId != parent.id ||
          !seen.add(id)) {
        return null;
      }
      final placeholder = id.startsWith(placeholderPrefix);
      final hasChildren = node.childIds.isNotEmpty;
      final isFile = node.type == tree.NodeType.file;
      if (directFiles && (placeholder || !isFile || hasChildren)) {
        directFiles = false;
      }
      if (!placeholder) rows.add(_row(node, depth));
      if (!isFile && hasChildren && expandedIds.contains(id)) {
        ancestors.add((parent, depth, cursor));
        parent = node;
        depth++;
        cursor = 0;
      }
    }
    return _VisibleBranch(directFiles ? _DirectFileRows(rows) : rows);
  }

  static List<tree.VisibleNode>? _flattenBranch(
    tree.TreeData data,
    Set<String> expandedIds,
    String branchId,
    String parentId,
    int startDepth,
  ) {
    final rows = <tree.VisibleNode>[];
    final seen = <String>{};
    final stack = <(String, String, int)>[(branchId, parentId, startDepth)];
    while (stack.isNotEmpty) {
      final (id, parent, depth) = stack.removeLast();
      final node = data.nodes[id];
      if (node == null ||
          node.id != id ||
          node.parentId != parent ||
          !seen.add(id)) {
        return null;
      }
      final hasChildren = node.childIds.isNotEmpty;
      if (!id.startsWith(placeholderPrefix)) {
        rows.add(_row(node, depth));
      }
      if (node.type != tree.NodeType.file &&
          hasChildren &&
          expandedIds.contains(id)) {
        for (var i = node.childIds.length - 1; i >= 0; i--) {
          stack.add((node.childIds[i], id, depth + 1));
        }
      }
    }
    return rows;
  }
}

abstract interface class _PathIndexedRows {
  String get _routeParentId;
  int _routeHeaderIndex(String nodeId);
  int _indexOnPath(
    String nodeId,
    tree.TreeData data,
    List<String>? path,
    int cursor,
  );
}

/// Resolve the parent chain once, then descend immutable row segments
/// using that path. Direct children need neither a path nor a seen set;
/// unusually deep chains switch to a set for bounded per-edge work.
int _lookupVisiblePath(
  _PathIndexedRows rows,
  String nodeId,
  tree.TreeData data,
) {
  final parentId = rows._routeParentId;
  if (nodeId == parentId) return rows._routeHeaderIndex(nodeId);
  var current = nodeId;
  List<String>? path;
  Set<String>? seen;
  while (true) {
    final node = data.nodes[current];
    if (node == null || node.id != current) return -1;
    final next = node.parentId;
    if (next == parentId) {
      if (path == null) return rows._indexOnPath(nodeId, data, null, 0);
      path.add(current);
      return rows._indexOnPath(nodeId, data, path, path.length - 1);
    }
    if (next.isEmpty || next == current) return -1;
    final chain = path ??= <String>[];
    chain.add(current);
    if (seen != null) {
      if (!seen.add(next)) return -1;
    } else {
      if (chain.contains(next)) return -1;
      if (chain.length >= 8) seen = {...chain, next};
    }
    current = next;
  }
}

/// Row buffers are owned by the flatten strategy and never mutated. The
/// branch-local index is allocated on first lookup and shared with later
/// publications that retain this branch, without storing global offsets.
final class _VisibleBranch {
  _VisibleBranch(this.rows, {this.children});
  final List<tree.VisibleNode> rows;
  final Map<String, _VisibleBranch>? children;
  late final Map<String, int> _index = {
    for (var i = 0; i < rows.length; i++) rows[i].id: i,
  };

  int indexOnPath(
    String id,
    tree.TreeData data,
    List<String>? path,
    int cursor,
  ) {
    // The target is the root of this exact visible branch. No branch-
    // local index (or another graph read) is needed for its own row.
    if (cursor < 0) {
      return rows.isNotEmpty && rows.first.id == id ? 0 : -1;
    }
    final current = rows;
    if (current is _PathIndexedRows) {
      return (current as _PathIndexedRows)._indexOnPath(id, data, path, cursor);
    }
    return indexOf(id, data);
  }

  int indexOf(String id, tree.TreeData data) {
    final indexed = rows;
    if (indexed is tree.IndexedVisibleRows) {
      return indexed.indexOfVisibleNode(id, data);
    }
    return _index[id] ?? -1;
  }
}

/// The view and controller can retain this exact immutable list. Its
/// storage holds only branch references, cumulative ends and root offsets.
final class _SegmentedVisibleRows extends UnmodifiableListView<tree.VisibleNode>
    implements tree.IndexedVisibleRows, _PathIndexedRows {
  _SegmentedVisibleRows(
    Map<String, _VisibleBranch> branches, {
    required String parentId,
    List<tree.VisibleNode> prefix = const [],
    required bool singlePathLookup,
  }) : this._(_SegmentStorage(branches, parentId, prefix), singlePathLookup);

  _SegmentedVisibleRows._(this._storage, this._singlePathLookup)
    : super(_storage);

  final _SegmentStorage _storage;
  final bool _singlePathLookup;

  @override
  Iterator<tree.VisibleNode> get iterator =>
      _storage.getRange(0, length).iterator;

  @override
  Iterable<tree.VisibleNode> getRange(int start, int end) =>
      _storage.getRange(start, end);

  @override
  int indexOfVisibleNode(String nodeId, tree.TreeData data) => _singlePathLookup
      ? _lookupVisiblePath(this, nodeId, data)
      : _storage.indexOfVisibleNode(nodeId, data);

  @override
  String get _routeParentId => _storage._parentId;

  @override
  int _routeHeaderIndex(String nodeId) => _storage._headerIndex(nodeId);

  @override
  int _indexOnPath(
    String nodeId,
    tree.TreeData data,
    List<String>? path,
    int cursor,
  ) => _storage._indexOnPath(nodeId, data, path, cursor);
}

final class _SegmentStorage extends ListBase<tree.VisibleNode> {
  _SegmentStorage(
    Map<String, _VisibleBranch> branches,
    this._parentId,
    this._prefix,
  ) {
    var offset = _prefix.length;
    if (_prefix.isNotEmpty) {
      _segments.add(_VisibleBranch(_prefix));
      _ends.add(offset);
    }
    for (final entry in branches.entries) {
      final branch = entry.value;
      if (branch.rows.isEmpty) continue;
      _locations[entry.key] = (branch, offset);
      _segments.add(branch);
      offset += branch.rows.length;
      _ends.add(offset);
    }
  }

  final String _parentId;
  final List<tree.VisibleNode> _prefix;
  final _locations = <String, (_VisibleBranch, int)>{};
  final _segments = <_VisibleBranch>[];
  final _ends = <int>[];

  @override
  int get length => _ends.isEmpty ? 0 : _ends.last;

  int _segmentIndex(int index) {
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

  int _startOf(int segment) => segment == 0 ? 0 : _ends[segment - 1];

  @override
  tree.VisibleNode operator [](int index) {
    RangeError.checkValidIndex(index, this);
    final segment = _segmentIndex(index);
    return _segments[segment].rows[index - _startOf(segment)];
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

  // Iterate a contiguous slice without a binary search for every row.
  Iterable<tree.VisibleNode> _range(int start, int end) sync* {
    if (start == end) return;
    var segment = _segmentIndex(start);
    var index = start;
    while (index < end) {
      final rows = _segments[segment].rows;
      final base = _startOf(segment);
      final limit = end < _ends[segment] ? end : _ends[segment];
      yield* rows.getRange(index - base, limit - base);
      index = limit;
      segment++;
    }
  }

  int _headerIndex(String nodeId) =>
      _prefix.isNotEmpty && _prefix.first.id == nodeId ? 0 : -1;

  int _indexOnPath(
    String nodeId,
    tree.TreeData data,
    List<String>? path,
    int cursor,
  ) {
    if (cursor < 0) return _headerIndex(nodeId);
    final child = path == null ? nodeId : path[cursor];
    final location = _locations[child];
    if (location == null) return -1;
    final local = location.$1.indexOnPath(nodeId, data, path, cursor - 1);
    return local < 0 ? -1 : location.$2 + local;
  }

  int indexOfVisibleNode(String nodeId, tree.TreeData data) {
    if (nodeId == _parentId) {
      return _prefix.isNotEmpty && _prefix.first.id == nodeId ? 0 : -1;
    }
    var current = nodeId;
    final seen = <String>{};
    while (seen.add(current)) {
      final node = data.nodes[current];
      if (node == null || node.id != current) return -1;
      if (node.parentId == _parentId) {
        final location = _locations[current];
        if (location == null) return -1;
        final local = location.$1.indexOf(nodeId, data);
        return local < 0 ? -1 : location.$2 + local;
      }
      if (node.parentId.isEmpty) return -1;
      current = node.parentId;
    }
    return -1;
  }
}

/// The compact direct-file base owns its rows and lazily builds one ID map.
/// Sparse publications share it, never forming a chain of prior snapshots.
final class _DirectFileBase {
  _DirectFileBase(this.rows);
  final List<tree.VisibleNode> rows;
  Map<String, int>? _index;

  bool get hasIndex => _index != null;

  Map<String, int> get index =>
      _index ??= {for (var i = 0; i < rows.length; i++) rows[i].id: i};
}

final class _DirectFileRows extends UnmodifiableListView<tree.VisibleNode>
    implements tree.IndexedVisibleRows {
  _DirectFileRows(List<tree.VisibleNode> rows)
    : this._(_DirectFileStorage(_DirectFileBase(rows), const {}));

  _DirectFileRows._(this._storage) : super(_storage);

  final _DirectFileStorage _storage;

  bool get _hasIndex => _storage.base.hasIndex;

  _DirectFileRows? withEdits(Map<int, tree.VisibleNode> edits, int maxRecords) {
    final merged = <int, tree.VisibleNode>{..._storage.edits, ...edits};
    if (merged.length > maxRecords) return null;
    return _DirectFileRows._(_DirectFileStorage(_storage.base, merged));
  }

  @override
  int indexOfVisibleNode(String nodeId, tree.TreeData data) =>
      _storage.indexOfId(nodeId);
}

final class _DirectFileStorage extends ListBase<tree.VisibleNode> {
  _DirectFileStorage(this.base, this.edits);

  final _DirectFileBase base;
  final Map<int, tree.VisibleNode> edits;
  late final Map<String, int> _indexEdits = {
    for (final i in edits.keys) base.rows[i].id: -1,
    for (final entry in edits.entries) entry.value.id: entry.key,
  };

  int indexOfId(String id) => _indexEdits[id] ?? base.index[id] ?? -1;

  @override
  int get length => base.rows.length;

  @override
  tree.VisibleNode operator [](int index) {
    RangeError.checkValidIndex(index, this);
    return edits[index] ?? base.rows[index];
  }

  @override
  set length(int value) => throw UnsupportedError('Immutable visible rows');

  @override
  void operator []=(int index, tree.VisibleNode value) =>
      throw UnsupportedError('Immutable visible rows');
}
