part of 'workspace_explorer.dart';

/// Avoid a full Dart -> Rust -> Dart projection roundtrip when a watcher
/// re-reads a directory with exactly the same ordered entry metadata.
/// Compare *all* fields that Rust receives: paths alone miss Git state,
/// file edits, symlinks, permissions and placeholder decisions.
@visibleForTesting
bool workspaceExplorerDirectoryChildrenUnchanged(
  List<native.WorkspaceFileEntry>? previous,
  List<native.WorkspaceFileEntry> current,
) => workspaceFileDirectoryChildrenUnchanged(previous, current);

extension _WorkspaceExplorerRefresh on _WorkspaceExplorerState {
  void _listenForRevealRequest() {
    ref.listen<WorkspaceExplorerRevealRequest?>(
      workspaceExplorerRevealControllerProvider,
      (previous, next) {
        if (next == null || next.workspaceId != widget.workspace.id) {
          return;
        }
        unawaited(_revealPendingPath(relativePath: next.relativePath));
      },
    );
  }

  Future<void> _bootstrapExplorer() async {
    final initialGeneration = _nativeProjectionGeneration;
    final warm = _hasProjection && _workspaceUiStateReady;
    await _startNativeWatcher();
    if (!mounted || initialGeneration != _nativeProjectionGeneration) return;
    if (warm) {
      // Keep the cached rows usable while the filesystem and Git refresh.
      // Use the same generation-guarded watcher path, including deletion
      // pruning and non-blocking Git badge reconciliation.
      final paths = _childrenByDirectory.keys.toList(growable: false)
        ..sort(_compareDirectoryDepth);
      _workspaceFiles.scheduleQuickOpenRefresh(
        workspacePath: widget.workspace.path,
        debounce: Duration.zero,
      );
      await _refreshWatchedDirectories(paths);
      if (!mounted || initialGeneration != _nativeProjectionGeneration) {
        return;
      }
      _expandedDirectoryPaths.removeWhere(
        (path) => !_isDirectoryEntry(_entryByPath[path]),
      );
      if (!_entryByPath.containsKey(_selectedRelativePath)) {
        _selectedRelativePath = null;
      }
      await _revealPendingPath();
      return;
    }
    final saved = await _readWorkspaceUiState();
    if (!mounted || initialGeneration != _nativeProjectionGeneration) return;
    final rootLoad = _reloadRoot(initialSnapshot: saved);
    final generation = _nativeProjectionGeneration;
    bool isCurrent() => mounted && generation == _nativeProjectionGeneration;
    await rootLoad;
    if (!isCurrent()) return;
    _workspaceUiStateReady = true;
    await _revealPendingPath();
  }

  void _saveWarmProjection(WorkspaceExplorer owner) {
    if (!_workspaceUiStateReady ||
        _loading ||
        !_hasProjection ||
        !owner.workspace.isActive ||
        !_childrenByDirectory.containsKey('')) {
      return;
    }
    final cache = _workspaceFiles.explorerWarmCache;
    if (_entryByPath.length > cache.maxRecords ||
        _childrenByDirectory.length > cache.maxRecords) {
      return;
    }
    cache.put(
      workspaceExplorerCacheKey(
        owner.workspace,
        owner.mode,
        owner.showHiddenFiles,
      ),
      WorkspaceExplorerCachedProjection(
        index: _projectionIndex.snapshotForCache(),
        nodes: _treeNodesById.snapshot(),
        expandedPaths: _expandedDirectoryPaths,
        selectedPath: _selectedRelativePath,
      ),
    );
  }

  void _restoreWarmProjection() {
    if (!widget.workspace.isActive) return;
    final snapshot = _workspaceFiles.explorerWarmCache.take(
      workspaceExplorerCacheKey(
        widget.workspace,
        widget.mode,
        widget.showHiddenFiles,
      ),
    );
    if (snapshot == null) return;
    _projectionIndex.replace(snapshot.index);
    _treeNodesById.replace(snapshot.nodes.entries);
    _hasProjection = true;
    _treeStructureRevision++;
    _entryProjectionRevision++;
    _expandedDirectoryPaths
      ..clear()
      ..addAll(snapshot.expandedPaths);
    _selectedRelativePath = snapshot.selectedPath;
    _rebuildTree(tryPreserveState: false);
    restoreWorkspaceExplorerControllerState(
      controller: _controller,
      index: _projectionIndex,
      expandedPaths: _expandedDirectoryPaths,
      selectedPath: _selectedRelativePath,
    );
    _loading = false;
    _workspaceUiStateReady = true;
  }

  Future<void> _restartExplorer() async {
    final generation = _nativeProjectionGeneration;
    await _stopNativeWatcher();
    // A newer workspace navigation may have started while the old native
    // stream was being cancelled. Only the latest request can re-bootstrap.
    if (!mounted || generation != _nativeProjectionGeneration) {
      return;
    }
    await _bootstrapExplorer();
  }

  Future<void> _restoreWorkspaceUiState({
    _WorkspaceExplorerUiState? snapshot,
  }) async {
    final generation = _nativeProjectionGeneration;
    bool isCurrent() => mounted && generation == _nativeProjectionGeneration;
    final savedState = snapshot ?? await _readWorkspaceUiState();
    if (!isCurrent()) return;
    if (savedState == null) {
      _expandedDirectoryPaths.clear();
      _selectedRelativePath = null;
      return;
    }

    final loadedDirectories = savedState.loadedDirectories.toList(
      growable: false,
    )..sort(_compareDirectoryDepth);
    for (final relativePath in loadedDirectories) {
      if (!isCurrent()) return;
      if (!_isDirectoryEntry(_entryByPath[relativePath])) {
        continue;
      }
      await _loadDirectory(relativePath);
    }
    if (!isCurrent()) return;

    _expandedDirectoryPaths
      ..clear()
      ..addAll(
        savedState.expandedDirectories.where(
          (path) => _isDirectoryEntry(_entryByPath[path]),
        ),
      );
    _selectedRelativePath =
        _entryByPath.containsKey(savedState.selectedRelativePath)
        ? savedState.selectedRelativePath
        : null;
    _publishPendingTreeStructure();

    restoreWorkspaceExplorerControllerState(
      controller: _controller,
      index: _projectionIndex,
      expandedPaths: _expandedDirectoryPaths,
      selectedPath: _selectedRelativePath,
    );
  }

  Future<void> _replaceDirectoryChildren(
    String relativePath,
    List<native.WorkspaceFileEntry> rawChildren,
    GitExplorerStatusSnapshot snapshot, {
    bool Function()? accept,
  }) {
    final generation = _nativeProjectionGeneration;
    // A watcher event can overlap user-triggered refreshes; serialize native
    // versions so a later directory replacement never races an earlier one.
    final update = _nativeProjectionQueue.then((_) async {
      if (!mounted ||
          generation != _nativeProjectionGeneration ||
          (accept != null && !accept())) {
        return;
      }
      final children = _workspaceFiles.prepareExplorerDirectoryRefresh(
        rawChildren,
        snapshot,
        _childrenByDirectory[relativePath],
      );
      if (children == null) {
        await _syncWatchedDirectories();
        return;
      }
      final replacement = native.WorkspaceExplorerDirectoryChildren(
        relativePath: relativePath,
        children: children,
      );
      if (!_nativeProjectionDisabled) {
        try {
          final handle = await _ensureNativeProjectionSession(generation);
          if (!mounted || generation != _nativeProjectionGeneration) return;
          final delta = await _workspaceFiles.updateExplorerProjectionSession(
            handle: handle,
            replacement: replacement,
          );
          if (!mounted || generation != _nativeProjectionGeneration) return;
          _applyNativeProjectionDelta(delta);
          _nativeProjectionHandle = native.WorkspaceExplorerProjectionHandle(
            id: handle.id,
            version: delta.version,
          );
          await _syncWatchedDirectories();
          return;
        } catch (_) {
          // An old projection may fail after a workspace switch. It must not
          // retire the newer workspace's active native handle or fallback.
          if (!mounted || generation != _nativeProjectionGeneration) return;
          // Older native binaries, lost handles or stale versions must never
          // strand the Explorer; the stateless Rust projection remains valid.
          _disposeNativeProjectionSession(bumpGeneration: false);
          _nativeProjectionDisabled = true;
        }
      }
      final projection = await _workspaceFiles.projectExplorerTree(
        workspaceName: widget.workspace.name,
        workspacePath: widget.workspace.path,
        directories: _directorySnapshots(),
        replacement: replacement,
      );
      if (!mounted || generation != _nativeProjectionGeneration) return;
      _applyProjection(projection);
      await _syncWatchedDirectories();
    });
    _nativeProjectionQueue = update.catchError((Object _) {});
    return update;
  }

  Future<native.WorkspaceExplorerProjectionHandle>
  _ensureNativeProjectionSession(int generation) async {
    final active = _nativeProjectionHandle;
    if (active != null) return active;
    final starting = _nativeProjectionStarting ??= _workspaceFiles
        .startExplorerProjectionSession(
          workspaceName: widget.workspace.name,
          workspacePath: widget.workspace.path,
          directories: _directorySnapshots(),
        );
    final handle = await starting;
    if (!mounted || generation != _nativeProjectionGeneration) {
      unawaited(
        _workspaceFiles
            .stopExplorerProjectionSession(handle: handle)
            .catchError((Object _) {}),
      );
      throw StateError(
        'Explorer projection was replaced during initialization',
      );
    }
    _nativeProjectionHandle = handle;
    return handle;
  }

  // Overflow recovery does not request another Git scan. Keep the existing
  // rows visible and re-read only directories that are already loaded.
  Future<void> _reconcileAllLoadedGitBadges() async {
    final generation = _nativeProjectionGeneration;
    final directories = _childrenByDirectory.keys.toList(growable: false)
      ..sort(_compareDirectoryDepth);
    bool isCurrent() => mounted && generation == _nativeProjectionGeneration;
    try {
      for (final path in directories) {
        if (!isCurrent()) return;
        if (!_childrenByDirectory.containsKey(path)) continue;
        await _refreshDirectory(
          path,
          refreshGitStatus: false,
          refreshQuickOpen: false,
          deferTreeRebuild: true,
        );
      }
    } finally {
      if (isCurrent()) _publishPendingTreeStructure();
    }
  }

  void _forgetRemovedDirectory(String path) {
    _directoryReadRevisions.remove(path);
    _gitBadgeQueue.remove(path);
  }

  void _applyNativeProjectionDelta(
    native.WorkspaceExplorerProjectionDelta delta,
  ) {
    final structural =
        !_hasProjection ||
        delta.changedNodes.isNotEmpty ||
        delta.removedNodeIds.isNotEmpty ||
        delta.changedBindings.isNotEmpty ||
        delta.removedBindingNodeIds.isNotEmpty ||
        delta.removedDirectoryPaths.isNotEmpty;
    if (!structural && delta.changedDirectories.isEmpty) return;

    _projectionIndex.apply(delta);
    for (final path in delta.removedDirectoryPaths) {
      if (!_childrenByDirectory.containsKey(path)) {
        _forgetRemovedDirectory(path);
      }
    }
    _entryProjectionRevision += 1;
    if (structural) {
      // Native includes the root on the first projection, even for an
      // empty directory. Unchanged Dart nodes and entries remain in place.
      _treeNodesById.applyDelta(
        delta.removedNodeIds,
        delta.changedNodes,
        keyOf: (node) => node.id,
        valueOf: _toDartExplorerTreeNode,
      );
      _hasProjection = true;
      _treeStructureRevision += 1;
    } else {
      // Repaint the instantiated rows without republishing the tree.
      _rowMetadataRevision.value += 1;
    }
  }

  void _disposeNativeProjectionSession({bool bumpGeneration = true}) {
    if (bumpGeneration) {
      _nativeProjectionGeneration += 1;
      _directoryReadBatch.clear();
      _directoryReadRevisions.clear();
      _gitBadgeQueue.clear();
      _cancelBatchedTreeRebuild();
      _publishedTreeStructureRevision = _treeStructureRevision;
      _gitSnapshotRefresh.clear();
      _gitStatusSnapshot = const GitExplorerStatusSnapshot.empty();
    }
    final active = _nativeProjectionHandle;
    final starting = _nativeProjectionStarting;
    _nativeProjectionHandle = null;
    _nativeProjectionStarting = null;
    if (active != null) {
      unawaited(
        _workspaceFiles
            .stopExplorerProjectionSession(handle: active)
            .catchError((Object _) {}),
      );
    } else if (starting != null) {
      unawaited(
        starting
            .then(
              (handle) =>
                  _workspaceFiles.stopExplorerProjectionSession(handle: handle),
            )
            .catchError((Object _) {}),
      );
    }
  }

  void _resetExplorerProjection() {
    _disposeNativeProjectionSession();
    // Pending native requests from the previous workspace may be slow or
    // unresponsive. Future requests belong to a new versioned session and
    // must not wait on the retired workspace's serialization chain.
    _nativeProjectionQueue = Future<void>.value();
    _nativeProjectionDisabled = false;
    _hasProjection = false;
    _treeNodesById.clear();
    _projectionIndex.clear();
    _entryProjectionRevision += 1;
  }

  void _applyProjection(native.WorkspaceExplorerTreeProjection projection) {
    final previousDirectories = _childrenByDirectory.keys.toList(
      growable: false,
    );
    _projectionIndex.replace(projection);
    for (final path in previousDirectories) {
      if (!_childrenByDirectory.containsKey(path)) {
        _forgetRemovedDirectory(path);
      }
    }
    _hasProjection = true;
    _treeStructureRevision += 1;
    _entryProjectionRevision += 1;
    _treeNodesById.replace(
      projection.nodes.map(
        (node) => MapEntry(node.id, _toDartExplorerTreeNode(node)),
      ),
    );
  }

  List<native.WorkspaceExplorerDirectoryChildren> _directorySnapshots() =>
      _projectionIndex.snapshots();
}
