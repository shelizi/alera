import 'package:alera/src/rust/api/workspace_files.dart' as native;

/// Owns the Dart entry projection. Native remains authoritative for tree
/// structure and bindings; only direct, uniquely owned directory children
/// are patched incrementally. Consumers must not mutate the exposed maps.
final class WorkspaceExplorerProjectionIndex {
  WorkspaceExplorerProjectionIndex({this.sparseMetadata = true});

  /// Patch same-order canonical directories without rebuilding their maps.
  final bool sparseMetadata;

  final childrenByDirectory = <String, List<native.WorkspaceFileEntry>>{};
  final entryByPath = <String, native.WorkspaceFileEntry>{};
  final entryByNodeId = <String, native.WorkspaceFileEntry>{};
  final _bindingPaths = <String, String>{};
  bool _directPaths = true;

  void clear() {
    childrenByDirectory.clear();
    entryByPath.clear();
    entryByNodeId.clear();
    _bindingPaths.clear();
    _directPaths = true;
  }

  void replace(native.WorkspaceExplorerTreeProjection projection) {
    clear();
    for (final directory in projection.directories) {
      childrenByDirectory[directory.relativePath] = directory.children;
      _directPaths = _directPaths && _isDirectDirectory(directory);
    }
    for (final binding in projection.entryBindings) {
      _bindingPaths[binding.nodeId] = binding.relativePath;
      _directPaths = _directPaths && _isDirectBinding(binding);
    }
    _rebuildEntryIndexes();
  }

  void apply(native.WorkspaceExplorerProjectionDelta delta) {
    if (sparseMetadata && _directPaths && _tryApplySameOrder(delta)) return;
    final affectedDirectories = <String>{
      ...delta.removedDirectoryPaths,
      for (final directory in delta.changedDirectories) directory.relativePath,
    };
    // A noncanonical payload can contain overlapping directory children or
    // arbitrary binding IDs. Retain the full-rebuild policy for the rest of
    // this generation, until a complete projection proves the invariant again.
    _directPaths =
        _directPaths &&
        delta.changedDirectories.every(_isDirectDirectory) &&
        delta.changedBindings.every(_isDirectBinding);

    if (_directPaths) {
      // Remove all old rows before adding new rows, regardless of delta order.
      for (final path in affectedDirectories) {
        for (final entry
            in childrenByDirectory[path] ??
                const <native.WorkspaceFileEntry>[]) {
          entryByPath.remove(entry.relativePath);
          entryByNodeId.remove(_nodeId(entry.relativePath));
        }
      }
    }

    for (final path in delta.removedDirectoryPaths) {
      childrenByDirectory.remove(path);
    }
    for (final directory in delta.changedDirectories) {
      childrenByDirectory[directory.relativePath] = directory.children;
    }
    for (final id in delta.removedBindingNodeIds) {
      _bindingPaths.remove(id);
      entryByNodeId.remove(id);
    }
    for (final binding in delta.changedBindings) {
      _bindingPaths[binding.nodeId] = binding.relativePath;
    }

    if (!_directPaths) {
      _rebuildEntryIndexes();
      return;
    }
    for (final path in affectedDirectories) {
      for (final entry
          in childrenByDirectory[path] ?? const <native.WorkspaceFileEntry>[]) {
        entryByPath[entry.relativePath] = entry;
        final id = _nodeId(entry.relativePath);
        // Do not manufacture bindings for placeholders or unbound entries.
        if (_bindingPaths[id] == entry.relativePath) {
          entryByNodeId[id] = entry;
        }
      }
    }
    // A binding can arrive without a directory change (e.g. an implicit
    // parent becomes bound). Resolve against the final entry map.
    for (final binding in delta.changedBindings) {
      final entry = entryByPath[binding.relativePath];
      if (entry == null) {
        entryByNodeId.remove(binding.nodeId);
      } else {
        entryByNodeId[binding.nodeId] = entry;
      }
    }
  }

  /// A previously validated directory with precisely the same ordered
  /// paths cannot acquire overlapping or duplicate ownership. Reconcile
  /// all entry metadata before touching any live maps; if any directory
  /// changes shape, or binding IDs are noncanonical, use the original path.
  bool _tryApplySameOrder(native.WorkspaceExplorerProjectionDelta delta) {
    if (delta.changedDirectories.isEmpty ||
        delta.removedDirectoryPaths.isNotEmpty ||
        !delta.changedBindings.every(_isDirectBinding)) {
      return false;
    }
    final seen = <String>{};
    final patches = <_DirectoryMetadataPatch>[];
    for (final directory in delta.changedDirectories) {
      final path = directory.relativePath;
      if (!seen.add(path)) return false;
      final previous = childrenByDirectory[path];
      final current = directory.children;
      if (previous == null || previous.length != current.length) return false;
      if (identical(previous, current)) continue;
      List<native.WorkspaceFileEntry>? reconciled;
      final changed = <native.WorkspaceFileEntry>[];
      for (var i = 0; i < current.length; i++) {
        final old = previous[i];
        final next = current[i];
        if (old.relativePath != next.relativePath) return false;
        // The generated value equality includes every native entry field.
        // Reuse equal rows even when FRB decoded fresh entry objects.
        if (old == next) continue;
        reconciled ??= List<native.WorkspaceFileEntry>.of(previous);
        reconciled[i] = next;
        changed.add(next);
      }
      if (reconciled != null) {
        patches.add(_DirectoryMetadataPatch(path, reconciled, changed));
      }
    }

    // Binding changes are authoritative and applied before entry patches.
    // Equal entries keep their previous object identity in both indexes.
    for (final id in delta.removedBindingNodeIds) {
      _bindingPaths.remove(id);
      entryByNodeId.remove(id);
    }
    for (final binding in delta.changedBindings) {
      _bindingPaths[binding.nodeId] = binding.relativePath;
    }
    for (final patch in patches) {
      childrenByDirectory[patch.path] = patch.children;
      for (final entry in patch.changed) {
        final path = entry.relativePath;
        entryByPath[path] = entry;
        final id = _nodeId(path);
        if (_bindingPaths[id] == path) {
          entryByNodeId[id] = entry;
        }
      }
    }
    for (final binding in delta.changedBindings) {
      final entry = entryByPath[binding.relativePath];
      if (entry == null) {
        entryByNodeId.remove(binding.nodeId);
      } else {
        entryByNodeId[binding.nodeId] = entry;
      }
    }
    return true;
  }

  /// Resolve only requested paths in the canonical index. For arbitrary
  /// native binding IDs, retain the original map iteration order and all
  /// aliases (restoration previously expanded every matching binding).
  Iterable<String> boundNodeIdsForPaths(Set<String> paths) sync* {
    if (paths.isEmpty) return;
    if (_directPaths) {
      for (final path in paths) {
        final id = _nodeId(path);
        if (entryByNodeId.containsKey(id)) yield id;
      }
      return;
    }
    for (final binding in entryByNodeId.entries) {
      if (paths.contains(binding.value.relativePath)) yield binding.key;
    }
  }

  String? firstBoundNodeIdForPath(String path) {
    if (_directPaths) {
      final id = _nodeId(path);
      return entryByNodeId.containsKey(id) ? id : null;
    }
    return boundNodeIdsForPaths({path}).firstOrNull;
  }

  List<native.WorkspaceExplorerDirectoryChildren> snapshots() {
    final paths = childrenByDirectory.keys.toList()..sort();
    return [
      for (final path in paths)
        native.WorkspaceExplorerDirectoryChildren(
          relativePath: path,
          children: childrenByDirectory[path]!,
        ),
    ];
  }

  void _rebuildEntryIndexes() {
    // Match the full native projection's directory and binding order when
    // nonstandard input permits duplicate entries. The last entry wins.
    entryByPath.clear();
    final paths = childrenByDirectory.keys.toList()..sort();
    for (final path in paths) {
      for (final entry in childrenByDirectory[path]!) {
        entryByPath[entry.relativePath] = entry;
      }
    }
    entryByNodeId.clear();
    final ids = _bindingPaths.keys.toList()..sort();
    for (final id in ids) {
      final entry = entryByPath[_bindingPaths[id]];
      if (entry != null) entryByNodeId[id] = entry;
    }
  }

  static String _nodeId(String path) => 'path:$path';

  static bool _isDirectBinding(native.WorkspaceExplorerEntryBinding binding) =>
      binding.nodeId == _nodeId(binding.relativePath);

  static bool _isDirectDirectory(
    native.WorkspaceExplorerDirectoryChildren directory,
  ) {
    final path = directory.relativePath;
    if (path.isNotEmpty &&
        path
            .split('/')
            .any((part) => part.isEmpty || part == '.' || part == '..')) {
      return false;
    }
    final prefix = path.isEmpty ? '' : '$path/';
    final seen = <String>{};
    for (final entry in directory.children) {
      final relative = entry.relativePath;
      if (!relative.startsWith(prefix)) return false;
      final name = relative.substring(prefix.length);
      if (name.isEmpty ||
          name == '.' ||
          name == '..' ||
          name.contains('/') ||
          !seen.add(relative)) {
        return false;
      }
    }
    return true;
  }
}

/// Owns the reconciled list and only its changed entries. The previous
/// directory list and its immutable entry objects are never modified.
final class _DirectoryMetadataPatch {
  _DirectoryMetadataPatch(this.path, this.children, this.changed);

  final String path;
  final List<native.WorkspaceFileEntry> children;
  final List<native.WorkspaceFileEntry> changed;
}
