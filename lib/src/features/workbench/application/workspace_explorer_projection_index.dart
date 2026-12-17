import 'package:alera/src/rust/api/workspace_files.dart' as native;

/// Owns the Dart entry projection. Native remains authoritative for tree
/// structure and bindings; only direct, uniquely owned directory children
/// are patched incrementally. Consumers must not mutate the exposed maps.
final class WorkspaceExplorerProjectionIndex {
  WorkspaceExplorerProjectionIndex({
    this.sparseMetadata = true,
    this.sparseStructure = true,
    this.compactInitial = true,
    this.compactAppendedDirectories = true,
    this.compactReplacement = true,
    this.compactBindingDeltas = true,
    this.compactBulkRemoval = true,
    this.compactDirectoryReplacement = true,
    this.compactBatchReplacement = true,
  });

  static const _maxStructuralEdits = 64;

  /// Patch same-order canonical directories without rebuilding their maps.
  final bool sparseMetadata;

  /// Also patch bounded ordered insertions and deletions.
  final bool sparseStructure;

  /// Build an initially empty direct index without a second path set
  /// or a redundant binding-resolution pass.
  final bool compactInitial;

  /// Load a new large direct directory without redundant binding resolution.
  final bool compactAppendedDirectories;

  /// Fuse full projection validation with its ordered index rebuild.
  final bool compactReplacement;

  /// Resolve binding-only changes in one pass without constructing node IDs.
  final bool compactBindingDeltas;

  /// Retain the small surviving indexes during large directory removals.
  final bool compactBulkRemoval;

  /// Fuse validation and reindexing for large existing directory replacements.
  final bool compactDirectoryReplacement;

  /// Fuse validation and indexing when several directory changes arrive together.
  final bool compactBatchReplacement;

  final childrenByDirectory = <String, List<native.WorkspaceFileEntry>>{};
  final entryByPath = <String, native.WorkspaceFileEntry>{};
  final entryByNodeId = <String, native.WorkspaceFileEntry>{};
  final _bindingPaths = <String, String>{};
  bool _directPaths = true;

  Set<String>? _loadedDirectoryPaths;

  /// Watch registration depends on directory membership, not entry
  /// metadata or the order of a directory's children. Publish one
  /// immutable key snapshot until a directory actually enters or leaves.
  Set<String> get loadedDirectoryPaths => _loadedDirectoryPaths ??=
      Set<String>.unmodifiable(childrenByDirectory.keys);

  void _putDirectory(String path, List<native.WorkspaceFileEntry> children) {
    if (_loadedDirectoryPaths != null &&
        !childrenByDirectory.containsKey(path)) {
      _loadedDirectoryPaths = null;
    }
    childrenByDirectory[path] = children;
  }

  void _removeDirectory(String path) {
    if (childrenByDirectory.remove(path) != null) {
      _loadedDirectoryPaths = null;
    }
  }

  void clear() {
    if (childrenByDirectory.isNotEmpty) _loadedDirectoryPaths = null;
    childrenByDirectory.clear();
    entryByPath.clear();
    entryByNodeId.clear();
    _bindingPaths.clear();
    _directPaths = true;
  }

  void replace(native.WorkspaceExplorerTreeProjection projection) {
    clear();
    if (compactReplacement && _tryReplaceCompact(projection)) return;
    for (final directory in projection.directories) {
      _putDirectory(directory.relativePath, directory.children);
      _directPaths = _directPaths && _isDirectDirectory(directory);
    }
    for (final binding in projection.entryBindings) {
      _bindingPaths[binding.nodeId] = binding.relativePath;
      _directPaths = _directPaths && _isDirectBinding(binding);
    }
    _rebuildEntryIndexes();
  }

  /// Preserve the legacy directory insertion order and sorted path/node
  /// index order. Duplicate directory payloads require the original
  /// validation of even the overwritten directories.
  bool _tryReplaceCompact(native.WorkspaceExplorerTreeProjection projection) {
    for (final directory in projection.directories) {
      final path = directory.relativePath;
      if (childrenByDirectory.containsKey(path)) {
        clear();
        return false;
      }
      _putDirectory(path, directory.children);
    }

    var sortedBindings = true;
    String? previousId;
    for (final binding in projection.entryBindings) {
      final id = binding.nodeId;
      final path = binding.relativePath;
      if (sortedBindings &&
          previousId != null &&
          previousId.compareTo(id) > 0) {
        sortedBindings = false;
      }
      previousId = id;
      _bindingPaths[id] = path;
      _directPaths =
          _directPaths &&
          id.length == path.length + 5 &&
          id.startsWith('path:') &&
          id.startsWith(path, 5);
    }

    final paths = childrenByDirectory.keys.toList()..sort();
    for (final path in paths) {
      _directPaths = _directPaths && _isCanonicalDirectoryPath(path);
      final prefix = path.isEmpty ? '' : '$path/';
      for (final entry in childrenByDirectory[path]!) {
        final relative = entry.relativePath;
        // Reuse the final map as the uniqueness check. Noncanonical
        // input still has the same sorted-directory last-wins behavior.
        _directPaths =
            _directPaths &&
            _isDirectChild(relative, prefix) &&
            !entryByPath.containsKey(relative);
        entryByPath[relative] = entry;
      }
    }

    if (sortedBindings) {
      // Native normally provides sorted binding IDs. The insertion order
      // already matches the legacy sorted result, including duplicates.
      for (final binding in _bindingPaths.entries) {
        final entry = entryByPath[binding.value];
        if (entry != null) entryByNodeId[binding.key] = entry;
      }
    } else {
      final ids = _bindingPaths.keys.toList()..sort();
      for (final id in ids) {
        final entry = entryByPath[_bindingPaths[id]];
        if (entry != null) entryByNodeId[id] = entry;
      }
    }
    return true;
  }

  void apply(native.WorkspaceExplorerProjectionDelta delta) {
    if (compactBindingDeltas &&
        _directPaths &&
        delta.changedDirectories.isEmpty &&
        delta.removedDirectoryPaths.isEmpty) {
      _applyBindingDelta(delta);
      return;
    }
    if (compactInitial &&
        _directPaths &&
        childrenByDirectory.isEmpty &&
        entryByPath.isEmpty &&
        entryByNodeId.isEmpty &&
        _bindingPaths.isEmpty &&
        delta.removedDirectoryPaths.isEmpty &&
        delta.removedBindingNodeIds.isEmpty &&
        delta.changedDirectories.isNotEmpty &&
        _trySeedDirectIndex(delta)) {
      return;
    }
    if (compactAppendedDirectories &&
        childrenByDirectory.isNotEmpty &&
        _directPaths &&
        delta.changedDirectories.length == 1 &&
        delta.removedDirectoryPaths.isEmpty &&
        delta.removedBindingNodeIds.isEmpty &&
        _tryAppendDirectDirectory(delta)) {
      return;
    }
    if (sparseMetadata && _directPaths && _tryApplySparse(delta)) return;
    if (compactDirectoryReplacement &&
        _directPaths &&
        delta.changedDirectories.length == 1 &&
        delta.removedDirectoryPaths.isEmpty &&
        _tryReplaceLoadedDirectory(delta)) {
      return;
    }
    final affectedDirectories = <String>{
      ...delta.removedDirectoryPaths,
      for (final directory in delta.changedDirectories) directory.relativePath,
    };
    if (compactBatchReplacement &&
        _directPaths &&
        affectedDirectories.length > 1 &&
        delta.changedDirectories.isNotEmpty &&
        _tryReplaceDirectoryBatch(delta, affectedDirectories)) {
      return;
    }
    // A noncanonical payload can contain overlapping directory children or
    // arbitrary binding IDs. Retain the full-rebuild policy for the rest of
    // this generation, until a complete projection proves the invariant again.
    _directPaths =
        _directPaths &&
        delta.changedDirectories.every(_isDirectDirectory) &&
        delta.changedBindings.every(_isDirectBinding);

    if (_directPaths &&
        !(compactBulkRemoval &&
            delta.removedDirectoryPaths.isNotEmpty &&
            _tryPruneAffectedDirectories(affectedDirectories))) {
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
      _removeDirectory(path);
    }
    for (final directory in delta.changedDirectories) {
      _putDirectory(directory.relativePath, directory.children);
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

  /// The sparse planner declined a batch. The final index is also the
  /// uniqueness check; do not validate all replacement rows in a separate
  /// pass or resolve their bindings twice.
  bool _tryReplaceDirectoryBatch(
    native.WorkspaceExplorerProjectionDelta delta,
    Set<String> affected,
  ) {
    // Benchmarks only justify this extra planning for multiple wide,
    // already-loaded replacements. Pure appends, small directories and
    // subtree removals keep the previously optimized general paths.
    if (delta.removedDirectoryPaths.isNotEmpty) return false;
    var wideReplacements = 0;
    for (final directory in delta.changedDirectories) {
      if (directory.children.length >= 1024 &&
          (childrenByDirectory[directory.relativePath]?.length ?? 0) >= 1024 &&
          ++wideReplacements == 2) {
        break;
      }
    }
    if (wideReplacements < 2) return false;

    final changedPaths = <String>{};
    var oldRows = 0;
    for (final directory in delta.changedDirectories) {
      final path = directory.relativePath;
      if (!changedPaths.add(path) || !_isCanonicalDirectoryPath(path)) {
        return false;
      }
      oldRows += childrenByDirectory[path]?.length ?? 0;
    }

    final allRowsAffected = oldRows == entryByPath.length;
    if (allRowsAffected) {
      entryByPath.clear();
      entryByNodeId.clear();
    } else if (!compactBulkRemoval || !_tryPruneAffectedDirectories(affected)) {
      for (final path in affected) {
        for (final entry
            in childrenByDirectory[path] ??
                const <native.WorkspaceFileEntry>[]) {
          entryByPath.remove(entry.relativePath);
          entryByNodeId.remove(_nodeId(entry.relativePath));
        }
      }
    }

    for (final directory in delta.changedDirectories) {
      _putDirectory(directory.relativePath, directory.children);
    }
    for (final id in delta.removedBindingNodeIds) {
      _bindingPaths.remove(id);
      if (!allRowsAffected) entryByNodeId.remove(id);
    }

    // Only surviving rows can resolve external bindings before the
    // replacements are installed. Defer publishing them until after the
    // affected rows so the original binding insertion order is preserved.
    List<MapEntry<String, native.WorkspaceFileEntry>>? externalBindings;
    for (final binding in delta.changedBindings) {
      final id = binding.nodeId;
      final relative = binding.relativePath;
      _bindingPaths[id] = relative;
      _directPaths =
          _directPaths &&
          id.length == relative.length + 5 &&
          id.startsWith('path:') &&
          id.startsWith(relative, 5);
      if (_directPaths && !allRowsAffected) {
        final entry = entryByPath[relative];
        if (entry != null) {
          (externalBindings ??= []).add(MapEntry(id, entry));
        }
      }
    }

    if (_directPaths) {
      for (final path in affected) {
        final rows = childrenByDirectory[path];
        if (rows == null) continue;
        final prefix = path.isEmpty ? '' : '$path/';
        for (final entry in rows) {
          final relative = entry.relativePath;
          if (!_isDirectChild(relative, prefix) ||
              entryByPath.containsKey(relative)) {
            _directPaths = false;
            break;
          }
          entryByPath[relative] = entry;
          final id = _nodeId(relative);
          if (_bindingPaths[id] == relative) entryByNodeId[id] = entry;
        }
        if (!_directPaths) break;
      }
    }
    if (!_directPaths) {
      _rebuildEntryIndexes();
      return true;
    }
    if (externalBindings != null) {
      for (final binding in externalBindings) {
        entryByNodeId[binding.key] = binding.value;
      }
    }
    return true;
  }

  /// The sparse planner has declined a single large directory replacement.
  /// Reuse the final path map to prove uniqueness while building it. If a
  /// malformed row or binding is encountered, rebuild from the already
  /// updated authoritative directory/binding maps in the original order.
  bool _tryReplaceLoadedDirectory(
    native.WorkspaceExplorerProjectionDelta delta,
  ) {
    final directory = delta.changedDirectories.single;
    final path = directory.relativePath;
    final previous = childrenByDirectory[path];
    final rows = directory.children;
    if (previous == null ||
        (previous.length <= _maxStructuralEdits &&
            rows.length <= _maxStructuralEdits)) {
      return false;
    }

    final allRowsAffected = previous.length == entryByPath.length;
    if (allRowsAffected) {
      entryByPath.clear();
      entryByNodeId.clear();
    } else if (!compactBulkRemoval || !_tryPruneAffectedDirectories({path})) {
      for (final entry in previous) {
        entryByPath.remove(entry.relativePath);
        entryByNodeId.remove(_nodeId(entry.relativePath));
      }
    }
    _putDirectory(path, rows);
    for (final id in delta.removedBindingNodeIds) {
      _bindingPaths.remove(id);
      if (!allRowsAffected) entryByNodeId.remove(id);
    }

    final prefix = path.isEmpty ? '' : '$path/';
    List<native.WorkspaceExplorerEntryBinding>? externalBindings;
    for (final binding in delta.changedBindings) {
      final id = binding.nodeId;
      final relative = binding.relativePath;
      _bindingPaths[id] = relative;
      _directPaths =
          _directPaths &&
          id.length == relative.length + 5 &&
          id.startsWith('path:') &&
          id.startsWith(relative, 5);
      if (_directPaths && !_isDirectChild(relative, prefix)) {
        (externalBindings ??= []).add(binding);
      }
    }
    if (_directPaths) {
      for (final entry in rows) {
        final relative = entry.relativePath;
        if (!_isDirectChild(relative, prefix) ||
            entryByPath.containsKey(relative)) {
          _directPaths = false;
          break;
        }
        entryByPath[relative] = entry;
        final id = _nodeId(relative);
        if (_bindingPaths[id] == relative) entryByNodeId[id] = entry;
      }
    }
    if (!_directPaths) {
      _rebuildEntryIndexes();
      return true;
    }

    // Canonical changed bindings owned by the replaced directory have
    // already been resolved in child order (or remain latent). Only
    // external bindings need the legacy final resolution pass.
    if (externalBindings != null) {
      for (final binding in externalBindings) {
        final entry = entryByPath[binding.relativePath];
        if (entry == null) {
          entryByNodeId.remove(binding.nodeId);
        } else {
          entryByNodeId[binding.nodeId] = entry;
        }
      }
    }
    return true;
  }

  /// This runs only after the bounded sparse planner declined the delta.
  /// When most entries disappear, retaining the few unaffected rows avoids
  /// per-removed-entry map deletion and temporary canonical node IDs.
  /// Existing index iteration order is observable, so keep it even if the
  /// surviving directories were loaded in a different order.
  bool _tryPruneAffectedDirectories(Set<String> affected) {
    var removedRows = 0;
    for (final path in affected) {
      removedRows += childrenByDirectory[path]?.length ?? 0;
    }
    final total = entryByPath.length;
    if (removedRows <= _maxStructuralEdits || removedRows * 10 < total * 9) {
      return false;
    }
    if (removedRows == total) {
      entryByPath.clear();
      entryByNodeId.clear();
      return true;
    }

    final survivors = <String>{
      for (final directory in childrenByDirectory.entries)
        if (!affected.contains(directory.key))
          for (final entry in directory.value) entry.relativePath,
    };
    final retainedPaths = <String, native.WorkspaceFileEntry>{
      for (final entry in entryByPath.entries)
        if (survivors.contains(entry.key)) entry.key: entry.value,
    };
    final retainedNodes = <String, native.WorkspaceFileEntry>{
      for (final entry in entryByNodeId.entries)
        if (survivors.contains(entry.value.relativePath))
          entry.key: entry.value,
    };
    entryByPath
      ..clear()
      ..addAll(retainedPaths);
    entryByNodeId
      ..clear()
      ..addAll(retainedNodes);
    // Keep all latent bindings. Explicit binding removals/additions and
    // replacement directory entries are reconciled by the caller.
    return true;
  }

  /// Without directory changes, each canonical binding can be resolved
  /// immediately. A noncanonical ID invalidates the direct-path invariant
  /// for the whole generation and restores the original sorted rebuild.
  void _applyBindingDelta(native.WorkspaceExplorerProjectionDelta delta) {
    for (final id in delta.removedBindingNodeIds) {
      _bindingPaths.remove(id);
      entryByNodeId.remove(id);
    }
    for (final binding in delta.changedBindings) {
      final id = binding.nodeId;
      final path = binding.relativePath;
      _bindingPaths[id] = path;
      _directPaths =
          _directPaths &&
          id.length == path.length + 5 &&
          id.startsWith('path:') &&
          id.startsWith(path, 5);
      if (!_directPaths) continue;
      final entry = entryByPath[path];
      if (entry == null) {
        entryByNodeId.remove(id);
      } else {
        entryByNodeId[id] = entry;
      }
    }
    if (!_directPaths) _rebuildEntryIndexes();
  }

  /// The empty graph has no old paths or bindings to reconcile.
  /// Keep the usual directory/child insertion order, and leave missing
  /// bindings unresolved until a later directory arrives. A malformed
  /// candidate is discarded synchronously before the legacy path runs.
  bool _trySeedDirectIndex(native.WorkspaceExplorerProjectionDelta delta) {
    for (final binding in delta.changedBindings) {
      if (!_isDirectBinding(binding)) {
        clear();
        return false;
      }
      _bindingPaths[binding.nodeId] = binding.relativePath;
    }

    for (final directory in delta.changedDirectories) {
      final path = directory.relativePath;
      if (childrenByDirectory.containsKey(path) ||
          !_isCanonicalDirectoryPath(path)) {
        clear();
        return false;
      }
      _putDirectory(path, directory.children);
      final prefix = path.isEmpty ? '' : '$path/';
      for (final entry in directory.children) {
        final relative = entry.relativePath;
        // Direct ownership makes the final path map itself a uniqueness
        // check; no temporary set of every child path is needed.
        if (!_isDirectChild(relative, prefix) ||
            entryByPath.containsKey(relative)) {
          clear();
          return false;
        }
        entryByPath[relative] = entry;
        final id = _nodeId(relative);
        if (_bindingPaths[id] == relative) {
          entryByNodeId[id] = entry;
        }
      }
    }
    // Every resolved binding was encountered in the ordered child walk.
    // Bindings for absent entries stay in _bindingPaths, not entryByNodeId.
    return true;
  }

  /// New, previously unloaded directories have no existing child entries.
  /// Restrict the fast path to large direct directories whose changed
  /// bindings belong entirely to that directory. Other deltas, including
  /// cross-directory links and removals, retain the general reconciliation.
  bool _tryAppendDirectDirectory(
    native.WorkspaceExplorerProjectionDelta delta,
  ) {
    final directory = delta.changedDirectories.single;
    final path = directory.relativePath;
    final rows = directory.children;
    if (rows.length <= _maxStructuralEdits ||
        childrenByDirectory.containsKey(path) ||
        !_isCanonicalDirectoryPath(path)) {
      return false;
    }
    final prefix = path.isEmpty ? '' : '$path/';
    for (final binding in delta.changedBindings) {
      final relative = binding.relativePath;
      // Check the canonical ID without allocating another path string.
      final id = binding.nodeId;
      if (id.length != relative.length + 5 ||
          !id.startsWith('path:') ||
          !id.startsWith(relative, 5) ||
          !_isDirectChild(relative, prefix)) {
        return false;
      }
    }

    // The live path map is also the uniqueness check. Until validation
    // succeeds, only the newly inserted prefix is changed. A rejected
    // candidate removes exactly those entries before the fallback runs.
    for (var i = 0; i < rows.length; i++) {
      final entry = rows[i];
      final relative = entry.relativePath;
      if (!_isDirectChild(relative, prefix) ||
          entryByPath.containsKey(relative)) {
        for (var j = 0; j < i; j++) {
          entryByPath.remove(rows[j].relativePath);
        }
        return false;
      }
      entryByPath[relative] = entry;
    }

    _putDirectory(path, rows);
    for (final binding in delta.changedBindings) {
      _bindingPaths[binding.nodeId] = binding.relativePath;
    }
    // Both newly delivered and previously latent bindings are resolved
    // in the original child order. Changed bindings outside that order
    // cannot resolve to existing rows, so no second pass is needed.
    for (final entry in rows) {
      final relative = entry.relativePath;
      final id = _nodeId(relative);
      if (_bindingPaths[id] == relative) {
        entryByNodeId[id] = entry;
      }
    }
    return true;
  }

  /// Prove every affected directory before touching any live index. A
  /// retained ordered run inherits the already validated direct ownership;
  /// only inserted paths need new ownership and uniqueness checks.
  bool _tryApplySparse(native.WorkspaceExplorerProjectionDelta delta) {
    if ((delta.changedDirectories.isEmpty &&
            delta.removedDirectoryPaths.isEmpty) ||
        (!sparseStructure && delta.removedDirectoryPaths.isNotEmpty) ||
        !delta.changedBindings.every(_isDirectBinding)) {
      return false;
    }
    final seen = <String>{};
    final patches = <_DirectoryEntryPatch>[];
    for (final path in delta.removedDirectoryPaths) {
      if (!seen.add(path)) return false;
      final previous = childrenByDirectory[path];
      if (previous == null) continue;
      if (previous.length > _maxStructuralEdits) return false;
      patches.add(
        _DirectoryEntryPatch(path, null, const [], [
          for (final row in previous) row.relativePath,
        ]),
      );
    }
    for (final directory in delta.changedDirectories) {
      final path = directory.relativePath;
      if (!seen.add(path)) return false;
      final previous = childrenByDirectory[path];
      final current = directory.children;
      if (identical(previous, current)) continue;
      final patch =
          (previous == null ? null : _planSameOrder(path, previous, current)) ??
          (sparseStructure ? _planStructural(directory, previous) : null);
      if (patch == null) return false;
      if (!identical(patch.children, previous)) patches.add(patch);
    }

    // Remove old paths before adding new ones, including directory
    // removals. Binding changes remain authoritative even when a path
    // disappears temporarily or is bound without a directory change.
    for (final patch in patches) {
      for (final path in patch.removed) {
        entryByPath.remove(path);
        entryByNodeId.remove(_nodeId(path));
      }
    }
    for (final id in delta.removedBindingNodeIds) {
      _bindingPaths.remove(id);
      entryByNodeId.remove(id);
    }
    for (final binding in delta.changedBindings) {
      _bindingPaths[binding.nodeId] = binding.relativePath;
    }
    for (final patch in patches) {
      final children = patch.children;
      if (children == null) {
        _removeDirectory(patch.path);
      } else {
        _putDirectory(patch.path, children);
      }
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

  static _DirectoryEntryPatch? _planSameOrder(
    String path,
    List<native.WorkspaceFileEntry> previous,
    List<native.WorkspaceFileEntry> current,
  ) {
    if (previous.length != current.length) return null;
    List<native.WorkspaceFileEntry>? reconciled;
    final changed = <native.WorkspaceFileEntry>[];
    for (var i = 0; i < current.length; i++) {
      final old = previous[i];
      final next = current[i];
      if (old.relativePath != next.relativePath) return null;
      // Generated value equality covers every native entry field.
      if (old == next) continue;
      reconciled ??= List<native.WorkspaceFileEntry>.of(previous);
      reconciled[i] = next;
      changed.add(next);
    }
    return _DirectoryEntryPatch(
      path,
      reconciled ?? previous,
      changed,
      const [],
    );
  }

  /// Match the new list against ordered runs of old paths and bounded
  /// insertions/deletions. Canonical global ownership makes an existing
  /// path an old child or a malformed/reordered entry, never a new one.
  /// No per-directory full membership map or full sort is needed.
  _DirectoryEntryPatch? _planStructural(
    native.WorkspaceExplorerDirectoryChildren directory,
    List<native.WorkspaceFileEntry>? previous,
  ) {
    final path = directory.relativePath;
    final current = directory.children;
    if (previous == null) {
      if (current.length > _maxStructuralEdits ||
          !_isDirectDirectory(directory)) {
        return null;
      }
      return _DirectoryEntryPatch(path, current, current, const []);
    }
    if ((current.length - previous.length).abs() > _maxStructuralEdits) {
      return null;
    }
    final prefix = path.isEmpty ? '' : '$path/';
    final removed = <String>[];
    final changed = <native.WorkspaceFileEntry>[];
    final inserted = <String>{};
    final reconciled = <native.WorkspaceFileEntry>[];
    var i = 0;
    var j = 0;
    var edits = 0;
    while (j < current.length) {
      final next = current[j];
      final id = next.relativePath;
      if (i < previous.length && previous[i].relativePath == id) {
        final old = previous[i++];
        if (old == next) {
          reconciled.add(old);
        } else {
          reconciled.add(next);
          changed.add(next);
        }
        j++;
        continue;
      }
      if (entryByPath.containsKey(id)) {
        // An existing child must appear later in the retained order.
        // Search only within the remaining edit budget; reordered or
        // duplicate old paths must use the conservative original path.
        var at = i + 1;
        final limit = i + _maxStructuralEdits - edits;
        while (at < previous.length &&
            at <= limit &&
            previous[at].relativePath != id) {
          at++;
        }
        if (at >= previous.length || at > limit) return null;
        while (i < at) {
          removed.add(previous[i++].relativePath);
          edits++;
        }
        continue;
      }
      if (++edits > _maxStructuralEdits ||
          !_isDirectChild(id, prefix) ||
          !inserted.add(id)) {
        return null;
      }
      changed.add(next);
      reconciled.add(next);
      j++;
    }
    if (edits + previous.length - i > _maxStructuralEdits) return null;
    while (i < previous.length) {
      removed.add(previous[i++].relativePath);
    }
    return _DirectoryEntryPatch(path, reconciled, changed, removed);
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

  /// Detached immutable directory and binding snapshot for warm navigation.
  /// The already projected Dart node graph is cached separately.
  native.WorkspaceExplorerTreeProjection snapshotForCache() =>
      native.WorkspaceExplorerTreeProjection(
        directories: List.unmodifiable([
          for (final directory in snapshots())
            native.WorkspaceExplorerDirectoryChildren(
              relativePath: directory.relativePath,
              children: List.unmodifiable(directory.children),
            ),
        ]),
        nodes: const [],
        entryBindings: List.unmodifiable([
          for (final binding in _bindingPaths.entries)
            native.WorkspaceExplorerEntryBinding(
              nodeId: binding.key,
              relativePath: binding.value,
            ),
        ]),
      );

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
    if (!_isCanonicalDirectoryPath(path)) return false;
    final prefix = path.isEmpty ? '' : '$path/';
    final seen = <String>{};
    for (final entry in directory.children) {
      final relative = entry.relativePath;
      if (!_isDirectChild(relative, prefix) || !seen.add(relative)) {
        return false;
      }
    }
    return true;
  }

  static bool _isCanonicalDirectoryPath(String path) =>
      path.isEmpty ||
      !path
          .split('/')
          .any((part) => part.isEmpty || part == '.' || part == '..');

  static bool _isDirectChild(String relative, String prefix) {
    if (!relative.startsWith(prefix)) return false;
    final start = prefix.length;
    final length = relative.length - start;
    return length > 0 &&
        relative.indexOf('/', start) < 0 &&
        !(length == 1 && relative.endsWith('.')) &&
        !(length == 2 && relative.endsWith('..'));
  }
}

/// A verified directory replacement or removal, with only its changed
/// and deleted entries. Earlier published lists are never mutated.
final class _DirectoryEntryPatch {
  _DirectoryEntryPatch(this.path, this.children, this.changed, this.removed);

  final String path;
  final List<native.WorkspaceFileEntry>? children;
  final List<native.WorkspaceFileEntry> changed;
  final List<String> removed;
}
