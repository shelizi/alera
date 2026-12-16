import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;

/// Watches the workspace even when the Explorer has never been mounted.
/// Acquires a shared native watcher lease for each visible search surface.
/// No inactive-workspace handles or polling timers are retained.
final class WorkspaceSearchFileWatcher {
  WorkspaceSearchFileWatcher({
    required WorkspaceFileService files,
    required this.onChanged,
    required this.onAttached,
    this.onBatch,
  }) : _files = files;

  final WorkspaceFileService _files;
  final void Function(String workspacePath) onChanged;
  final void Function(String workspacePath) onAttached;
  final void Function(String workspacePath, native.WorkspaceExplorerWatchBatch)?
  onBatch;
  String? _path;
  void Function()? _release;

  void watch(String? path) {
    if (_path == path) return;
    _release?.call();
    _release = null;
    _path = path;
    if (path == null) return;
    _release = _files.searchWatchPool.acquire(
      workspacePath: path,
      onBatch: (batch) {
        if (_path != path) return;
        final receiver = onBatch;
        if (receiver != null) {
          receiver(path, batch);
        } else if (touchesSearch(batch.changedRelativePaths)) {
          onChanged(path);
        }
      },
      onAttached: () {
        if (_path == path) onAttached(path);
      },
      onLost: () {
        if (_path == path) onChanged(path);
      },
    );
  }

  /// VCS database/index/ref churn does not affect text matches. Preserve
  /// ignore configuration and root/unknown hints, including overflow.
  static bool touchesSearch(List<String> paths) {
    if (paths.isEmpty) return true;
    for (final path in paths) {
      if (path.isEmpty) return true;
      final parts = path.replaceAll('\\', '/').toLowerCase().split('/');
      final git = parts.indexOf('.git');
      if (git >= 0) {
        if (git == parts.length - 1 ||
            const {
              'info',
              'config',
              'config.worktree',
            }.contains(parts[git + 1])) {
          return true;
        }
        continue;
      }
      if (!parts.contains('.hg') && !parts.contains('.svn')) return true;
    }
    return false;
  }

  void dispose() {
    watch(null);
  }
}
