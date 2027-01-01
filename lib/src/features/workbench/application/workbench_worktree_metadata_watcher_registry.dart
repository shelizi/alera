import 'dart:async';

import 'package:alera/src/features/app_window/domain/app_foreground.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/git_worktree_metadata_watcher.dart';
import 'package:alera/src/features/workbench/application/workbench_background_task_pool.dart';
import 'package:path/path.dart' as p;

abstract interface class WorkbenchWorktreeMetadataWatcherHandle {
  String get repoPath;

  void start();

  Future<void> suspendRefresh();

  void resumeRefresh();

  /// Refreshes after a time in which nobody could see the app.
  void recheck();

  Future<void> dispose();
}

typedef WorkbenchWorktreeMetadataWatcherFactory =
    WorkbenchWorktreeMetadataWatcherHandle Function({
      required String repoPath,
      required Future<void> Function() onRefresh,
    });

final class WorkbenchWorktreeMetadataWatcherRegistry {
  WorkbenchWorktreeMetadataWatcherRegistry({
    WorkbenchWorktreeMetadataWatcherFactory? factory,
    int maxConcurrentRefreshes = 4,
    int maxConcurrentMetadataProbes = 4,
    AppForeground Function()? foreground,
  }) : _factory = factory,
       _foreground = foreground,
       _refreshPool = WorkbenchBackgroundTaskPool(
         maxConcurrent: maxConcurrentRefreshes,
       ),
       _metadataProbePool = WorkbenchBackgroundTaskPool(
         maxConcurrent: maxConcurrentMetadataProbes,
       );

  final WorkbenchWorktreeMetadataWatcherFactory? _factory;
  final WorkbenchBackgroundTaskPool _refreshPool;
  final WorkbenchBackgroundTaskPool _metadataProbePool;
  // Read on the first sync only, so disposing never asks for it.
  final AppForeground Function()? _foreground;
  StreamSubscription<bool>? _foregroundSub;
  final Map<String, WorkbenchWorktreeMetadataWatcherHandle> _watchers =
      <String, WorkbenchWorktreeMetadataWatcherHandle>{};

  void sync(
    Project project, {
    required Future<void> Function(String projectId) onRefresh,
  }) {
    _foregroundSub ??= _foreground?.call().changes.listen((visible) {
      if (!visible) return;
      for (final watcher in _watchers.values) {
        watcher.recheck();
      }
    });
    final existing = _watchers[project.id];
    if (!project.supportsLinkedWorkspaces) {
      _remove(project.id);
      return;
    }
    if (existing != null && p.equals(existing.repoPath, project.repoPath)) {
      return;
    }

    _remove(project.id);
    WorkbenchWorktreeMetadataWatcherHandle? watcher;
    Future<void> refreshIfCurrent() async {
      if (watcher != null && identical(_watchers[project.id], watcher)) {
        await onRefresh(project.id);
      }
    }

    final factory = _factory;
    final created = factory != null
        ? factory(repoPath: project.repoPath, onRefresh: refreshIfCurrent)
        : _createGitWatcher(
            repoPath: project.repoPath,
            onRefresh: refreshIfCurrent,
            refreshPool: _refreshPool,
            metadataProbePool: _metadataProbePool,
          );
    watcher = created;
    _watchers[project.id] = created;
    created.start();
  }

  Future<T> withRefreshSuspended<T>(
    String projectId,
    Future<T> Function() action,
  ) async {
    final watcher = _watchers[projectId];
    await watcher?.suspendRefresh();
    try {
      return await action();
    } finally {
      watcher?.resumeRefresh();
    }
  }

  void prune(Set<String> validProjectIds) {
    final removedProjectIds = _watchers.keys
        .where((projectId) => !validProjectIds.contains(projectId))
        .toList(growable: false);
    for (final projectId in removedProjectIds) {
      _remove(projectId);
    }
  }

  void disposeAll() {
    unawaited(_foregroundSub?.cancel());
    _foregroundSub = null;
    final watchers = _watchers.values.toList(growable: false);
    _watchers.clear();
    for (final watcher in watchers) {
      unawaited(watcher.dispose());
    }
  }

  void _remove(String projectId) {
    final watcher = _watchers.remove(projectId);
    if (watcher != null) {
      unawaited(watcher.dispose());
    }
  }
}

WorkbenchWorktreeMetadataWatcherHandle _createGitWatcher({
  required String repoPath,
  required Future<void> Function() onRefresh,
  required WorkbenchBackgroundTaskPool refreshPool,
  required WorkbenchBackgroundTaskPool metadataProbePool,
}) {
  return _GitWorktreeMetadataWatcherHandle(
    GitWorktreeMetadataWatcher(
      repoPath: repoPath,
      onRefresh: onRefresh,
      refreshPool: refreshPool,
      metadataProbePool: metadataProbePool,
    ),
  );
}

final class _GitWorktreeMetadataWatcherHandle
    implements WorkbenchWorktreeMetadataWatcherHandle {
  _GitWorktreeMetadataWatcherHandle(this._watcher);

  final GitWorktreeMetadataWatcher _watcher;

  @override
  String get repoPath => _watcher.repoPath;

  @override
  void start() => unawaited(_watcher.start());

  @override
  Future<void> suspendRefresh() => _watcher.suspendRefresh();

  @override
  void resumeRefresh() => _watcher.resumeRefresh();

  @override
  void recheck() => _watcher.recheck();

  @override
  Future<void> dispose() => _watcher.dispose();
}
