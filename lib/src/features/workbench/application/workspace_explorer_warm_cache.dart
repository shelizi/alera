import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter_directory_tree/flutter_directory_tree.dart' as tree;

typedef WorkspaceExplorerCacheKey = ({
  String hostId,
  String projectId,
  String workspaceId,
  String? instanceId,
  DateTime createdAt,
  String path,
  String name,
  String? branch,
  WorkspaceExplorerMode mode,
  bool showHidden,
});

WorkspaceExplorerCacheKey workspaceExplorerCacheKey(
  Workspace workspace,
  WorkspaceExplorerMode mode,
  bool showHidden,
) => (
  hostId: workspace.hostId,
  projectId: workspace.projectId,
  workspaceId: workspace.id,
  instanceId: workspace.instanceId,
  createdAt: workspace.createdAt,
  path: workspace.path,
  name: workspace.name,
  branch: workspace.branch,
  mode: mode,
  showHidden: showHidden,
);

final class WorkspaceExplorerCachedProjection {
  WorkspaceExplorerCachedProjection({
    required this.index,
    required Map<String, tree.TreeNode> nodes,
    required Set<String> expandedPaths,
    required this.selectedPath,
  }) : nodes = Map.unmodifiable(nodes),
       expandedPaths = Set.unmodifiable(expandedPaths);

  // The index contains immutable directory children and binding lists.
  // Node snapshots are already immutable in the Explorer tree controller.
  final native.WorkspaceExplorerTreeProjection index;
  final Map<String, tree.TreeNode> nodes;
  final Set<String> expandedPaths;
  final String? selectedPath;
}

/// Cache inactive workspace data, never widgets, watchers or native handles.
/// A hit is provisional and must be reconciled against the filesystem.
final class WorkspaceExplorerWarmCache {
  WorkspaceExplorerWarmCache({
    this.maxWorkspaces = 8,
    this.maxRecords = 24000,
    this.maxCodeUnits = 2000000,
    this.maxAge = const Duration(minutes: 5),
    DateTime Function()? now,
  }) : _now = now ?? DateTime.now;

  final int maxWorkspaces;
  final int maxRecords;
  final int maxCodeUnits;
  final Duration maxAge;
  final DateTime Function() _now;
  final _entries = <WorkspaceExplorerCacheKey, _CachedProjection>{};
  int _records = 0;
  int _codeUnits = 0;

  int get count => _entries.length;
  int get retainedRecords => _records;

  void put(
    WorkspaceExplorerCacheKey key,
    WorkspaceExplorerCachedProjection value,
  ) {
    _remove(key);
    final time = _now();
    _pruneExpired(time);
    var records = value.nodes.length + value.expandedPaths.length;
    var units = key.path.length + key.name.length;
    for (final node in value.nodes.values) {
      units += node.id.length + node.name.length + node.virtualPath.length;
      records += node.childIds.length;
      for (final child in node.childIds) {
        units += child.length;
      }
      units += key.path.length;
      if (records > maxRecords || units > maxCodeUnits) return;
    }
    for (final directory in value.index.directories) {
      records += 1 + directory.children.length;
      units += directory.relativePath.length;
      if (records > maxRecords || units > maxCodeUnits) return;
      for (final child in directory.children) {
        units +=
            child.relativePath.length +
            child.name.length +
            child.contentToken.length;
        if (units > maxCodeUnits) return;
      }
    }
    for (final binding in value.index.entryBindings) {
      records++;
      units += binding.nodeId.length + binding.relativePath.length;
      if (records > maxRecords || units > maxCodeUnits) return;
    }
    for (final path in value.expandedPaths) {
      units += path.length;
    }
    units += value.selectedPath?.length ?? 0;
    if (records > maxRecords || units > maxCodeUnits) return;
    _entries[key] = _CachedProjection(value, time, records, units);
    _records += records;
    _codeUnits += units;
    while (_entries.isNotEmpty &&
        (_entries.length > maxWorkspaces ||
            _records > maxRecords ||
            _codeUnits > maxCodeUnits)) {
      _remove(_entries.keys.first);
    }
  }

  /// Transfer ownership to the active Explorer. Reinsert on leaving the
  /// workspace, so the most recently used inactive snapshot stays newest.
  WorkspaceExplorerCachedProjection? take(WorkspaceExplorerCacheKey key) {
    _pruneExpired(_now());
    return _remove(key)?.value;
  }

  void _pruneExpired(DateTime time) {
    for (final key in _entries.keys.toList(growable: false)) {
      final age = time.difference(_entries[key]!.storedAt);
      if (age.isNegative || age >= maxAge) _remove(key);
    }
  }

  _CachedProjection? _remove(WorkspaceExplorerCacheKey key) {
    final removed = _entries.remove(key);
    if (removed != null) {
      _records -= removed.records;
      _codeUnits -= removed.codeUnits;
    }
    return removed;
  }

  void clear() {
    _entries.clear();
    _records = 0;
    _codeUnits = 0;
  }
}

final class _CachedProjection {
  const _CachedProjection(
    this.value,
    this.storedAt,
    this.records,
    this.codeUnits,
  );

  final WorkspaceExplorerCachedProjection value;
  final DateTime storedAt;
  final int records;
  final int codeUnits;
}
