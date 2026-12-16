part of 'workspace_explorer.dart';

/// Testable filtering boundary for native directory-watch batches.
@visibleForTesting
bool workspaceExplorerWatcherTouchesSearch({
  required List<String> changedRelativePaths,
  required Set<String> excludedDirectories,
}) {
  if (changedRelativePaths.isEmpty) return true;
  final excluded = _watcherSearchExclusions(excludedDirectories);
  return changedRelativePaths.any(
    (path) => _watcherPathTouchesSearch(path, excluded),
  );
}

Set<String> _watcherSearchExclusions(Iterable<String> names) => {
  '.git',
  '.hg',
  '.svn',
  for (final name in names) name.toLowerCase(),
};

bool _watcherPathTouchesSearch(String path, Set<String> excluded) {
  if (path.isEmpty) return true;
  var start = 0;
  while (true) {
    final end = path.indexOf('/', start);
    final part = path
        .substring(start, end < 0 ? path.length : end)
        .toLowerCase();
    if (part == '.git') {
      // Preserve ignore configuration, worktree boundaries and a
      // replaced .git file; ignore ordinary object/ref churn.
      if (end < 0) return true;
      final nextEnd = path.indexOf('/', end + 1);
      final next = path
          .substring(end + 1, nextEnd < 0 ? path.length : nextEnd)
          .toLowerCase();
      return const {
        'info',
        'config',
        'config.worktree',
        'worktrees',
      }.contains(next);
    }
    if (excluded.contains(part)) return false;
    if (end < 0) return true;
    start = end + 1;
  }
}

enum WorkspaceExplorerWatchSearchRefresh { none, deferred, incremental, full }

/// Classify once per batch. An empty/root hint always requires full
/// reconciliation. Otherwise a relevant prompt change takes priority over
/// deferred ordinary-file changes; excluded paths never trigger refresh.
WorkspaceExplorerWatchSearchRefresh workspaceExplorerWatchSearchRefresh({
  required List<String> changedRelativePaths,
  required List<String>? deferredQuickOpenPaths,
  required Iterable<String> excludedDirectories,
}) {
  // Root hints dominate every other event. Check before allocating the
  // exclusion/deferred sets or inspecting individual path components.
  if (changedRelativePaths.isEmpty || changedRelativePaths.contains('')) {
    return WorkspaceExplorerWatchSearchRefresh.full;
  }
  final excluded = _watcherSearchExclusions(excludedDirectories);
  final deferred = deferredQuickOpenPaths?.toSet() ?? const <String>{};
  var hasDeferred = false;
  for (final path in changedRelativePaths) {
    final isDeferred = deferred.contains(path);
    if (isDeferred && hasDeferred) continue;
    if (!_watcherPathTouchesSearch(path, excluded)) continue;
    if (!isDeferred) return WorkspaceExplorerWatchSearchRefresh.incremental;
    hasDeferred = true;
  }
  if (hasDeferred) return WorkspaceExplorerWatchSearchRefresh.deferred;
  return WorkspaceExplorerWatchSearchRefresh.none;
}

extension _WorkspaceExplorerWatcher on _WorkspaceExplorerState {
  Future<void> _startNativeWatcher() async {
    if (!mounted || _watcherHandle != null) return;
    final generation = _watcherGeneration;
    final workspacePath = widget.workspace.path;
    try {
      final handle = await _workspaceFiles.startExplorerWatcher(
        workspacePath: workspacePath,
      );
      if (!mounted ||
          generation != _watcherGeneration ||
          widget.workspace.path != workspacePath) {
        await _workspaceFiles.stopExplorerWatcher(handle: handle);
        return;
      }
      _watcherHandle = handle;
      _watchSubscription = _workspaceFiles
          .watchExplorerEvents(handle: handle)
          .listen(
            (batch) {
              if (mounted && generation == _watcherGeneration) {
                _scheduleWatchedRefresh(batch);
              }
            },
            onError: (Object _) => _scheduleWatcherRecovery(generation),
            onDone: () => _scheduleWatcherRecovery(generation),
          );
      await _syncWatchedDirectories();
      if (generation == _watcherGeneration && _watcherRetryTimer == null) {
        _watcherFailureCount = 0;
      }
    } catch (_) {
      _scheduleWatcherRecovery(generation);
    }
  }

  /// OS watcher overflow, failed startup or a closed event stream may leave
  /// Explorer rows and Quick Open stale. Reconcile immediately, then reattach.
  void _scheduleWatcherRecovery(int generation) {
    if (!mounted ||
        generation != _watcherGeneration ||
        _watcherRetryTimer != null ||
        _watcherRecoveryInFlight) {
      return;
    }
    _watchQuickOpenRefreshQueue.enqueue(const <String>[
      'full',
    ], immediate: true);
    _watchRefreshQueue.enqueue(const <String>[''], immediate: true);
    final exponent = _watcherFailureCount.clamp(0, 4);
    _watcherFailureCount += 1;
    _watcherRetryTimer = Timer(
      Duration(milliseconds: 300 * (1 << exponent)),
      () {
        _watcherRetryTimer = null;
        if (mounted && generation == _watcherGeneration) {
          unawaited(_restartNativeWatcher(generation));
        }
      },
    );
  }

  Future<void> _restartNativeWatcher(int generation) async {
    if (!mounted ||
        generation != _watcherGeneration ||
        _watcherRecoveryInFlight) {
      return;
    }
    _watcherRecoveryInFlight = true;
    final workspacePath = widget.workspace.path;
    try {
      await _stopNativeWatcher(discardPending: false);
    } finally {
      _watcherRecoveryInFlight = false;
    }
    if (mounted && widget.workspace.path == workspacePath) {
      await _startNativeWatcher();
      // An in-flight reconciliation may have been invalidated when the
      // watcher generation changed. Always reconcile once after reattach.
      if (mounted && _watcherHandle != null) {
        _watchRefreshQueue.enqueue(const <String>[''], immediate: true);
        _watchQuickOpenRefreshQueue.enqueue(const <String>[
          'full',
        ], immediate: true);
      }
    }
  }

  Future<void> _stopNativeWatcher({bool discardPending = true}) async {
    _watcherGeneration += 1;
    _watcherRetryTimer?.cancel();
    _watcherRetryTimer = null;
    final subscription = _watchSubscription;
    final handle = _watcherHandle;
    _watchSubscription = null;
    _watcherHandle = null;
    if (discardPending) {
      _watchRefreshQueue.clear();
      _watchQuickOpenRefreshQueue.clear();
      _watchDeferredQuickOpenQueue.clear();
    }
    _lastSyncedWatchedDirectories = null;
    // Cancellation may stall if a platform event stream never acknowledges
    // teardown. Generation guards already reject the old stream: do not keep
    // the next Workspace behind a permanently animated loading indicator.
    if (subscription != null) {
      try {
        await subscription.cancel().timeout(const Duration(milliseconds: 300));
      } catch (_) {
        // Best-effort stream cleanup continues after the bounded wait.
      }
    }
    if (handle != null) {
      try {
        await _workspaceFiles
            .stopExplorerWatcher(handle: handle)
            .timeout(const Duration(milliseconds: 500));
      } catch (_) {
        // Native cleanup is best effort; a stale handle must not block UI.
      }
    }
  }

  Future<void> _syncWatchedDirectories() async {
    final handle = _watcherHandle;
    if (handle == null) {
      return;
    }
    final watchedPaths = _projectionIndex.loadedDirectoryPaths;
    final lastSynced = _lastSyncedWatchedDirectories;
    if (identical(lastSynced, watchedPaths)) return;
    if (lastSynced != null &&
        lastSynced.length == watchedPaths.length &&
        lastSynced.containsAll(watchedPaths)) {
      _lastSyncedWatchedDirectories = watchedPaths;
      return;
    }
    _lastSyncedWatchedDirectories = watchedPaths;
    final generation = _watcherGeneration;
    try {
      await _workspaceFiles.updateExplorerWatcher(
        handle: handle,
        watchedRelativePaths: watchedPaths.toList(growable: false),
      );
    } catch (_) {
      // A failure from a retired watcher must not invalidate the new
      // handle's cached membership or schedule recovery for that handle.
      if (!mounted ||
          generation != _watcherGeneration ||
          _watcherHandle != handle) {
        return;
      }
      _lastSyncedWatchedDirectories = null;
      _scheduleWatcherRecovery(generation);
    }
  }

  void _scheduleWatchedRefresh(native.WorkspaceExplorerWatchBatch batch) {
    final refresh = workspaceExplorerWatchSearchRefresh(
      changedRelativePaths: batch.changedRelativePaths,
      deferredQuickOpenPaths: batch.deferredQuickOpenPaths,
      excludedDirectories: ref
          .read(settingsControllerProvider)
          .editor
          .quickOpenExcludedDirectories,
    );
    switch (refresh) {
      case WorkspaceExplorerWatchSearchRefresh.full:
      case WorkspaceExplorerWatchSearchRefresh.incremental:
        _watchDeferredQuickOpenQueue.clear();
        // Unknown path detail (overflow/rescan) must not rely on an
        // incremental search hint.
        _watchQuickOpenRefreshQueue.enqueue(
          refresh == WorkspaceExplorerWatchSearchRefresh.full
              ? const <String>['full']
              : const <String>['index'],
        );
      case WorkspaceExplorerWatchSearchRefresh.deferred:
        _watchDeferredQuickOpenQueue.enqueue(const <String>['index']);
      case WorkspaceExplorerWatchSearchRefresh.none:
        break;
    }
    _watchRefreshQueue.enqueue(batch.directoryRelativePaths);
  }

  Future<void> _scheduleWatchedQuickOpenRefresh(List<String> requests) async {
    if (!mounted) return;
    _watchDeferredQuickOpenQueue.clear();
    // The prompt/deferred queue has already bounded the wait. Do not
    // restart the backend's debounce on every watcher notification.
    _workspaceFiles.scheduleQuickOpenRefresh(
      workspacePath: widget.workspace.path,
      debounce: Duration.zero,
      allowIncremental: !requests.contains('full'),
    );
  }

  Future<void> _refreshWatchedDirectories(List<String> relativePaths) async {
    final generation = _watcherGeneration;
    final projectionGeneration = _nativeProjectionGeneration;
    final workspacePath = widget.workspace.path;
    bool projectionIsCurrent() =>
        mounted &&
        projectionGeneration == _nativeProjectionGeneration &&
        workspacePath == widget.workspace.path;
    bool isCurrent() =>
        projectionIsCurrent() && generation == _watcherGeneration;
    final gitRefresh = _refreshGitStatusSnapshot();
    if (!isCurrent()) return;
    try {
      for (final relativePath in relativePaths) {
        if (!isCurrent()) return;
        if (!_childrenByDirectory.containsKey(relativePath)) continue;
        await _refreshDirectory(
          relativePath,
          refreshGitStatus: false,
          refreshQuickOpen: false,
          deferTreeRebuild: true,
          pendingGitRefresh: gitRefresh,
        );
      }
    } finally {
      // Even if the watcher restarts or a later directory fails, publish
      // structural changes already accepted by the still-current projection.
      if (projectionIsCurrent()) _publishPendingTreeStructure();
    }
  }
}
