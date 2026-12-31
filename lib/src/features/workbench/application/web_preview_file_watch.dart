import 'dart:async';

import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter/foundation.dart';

/// Tells a preview that a file its page read was saved. Only the folders of
/// those files are watched.
class WebPreviewFileWatch({
  required final WorkspaceFileService _files,
  required final String _workspacePath,
  required final VoidCallback _onChanged,
}) {
  /// Editors and build tools write several files at once.
  static const settle = Duration(milliseconds: 250);

  final _read = <String>{};
  final _folders = <String>{};
  native.WorkspaceExplorerWatcherHandle? _handle;
  StreamSubscription<native.WorkspaceExplorerWatchBatch>? _events;
  Future<void> _work = Future<void>.value();
  Timer? _timer;
  bool _closed = false;

  void add(String path) {
    if (_closed || !_read.add(path)) return;
    final slash = path.lastIndexOf('/');
    if (_folders.add(slash < 0 ? '' : path.substring(0, slash))) {
      _work = _work.then((_) => _watch());
    }
  }

  Future<void> _watch() async {
    if (_closed) return;
    try {
      final handle = _handle ??= await _files.startExplorerWatcher(
        workspacePath: _workspacePath,
      );
      _events ??= _files
          .watchExplorerEvents(handle: handle)
          .listen(
            (batch) => _changed(batch.changedRelativePaths),
            onError: (_) {},
          );
      await _files.updateExplorerWatcher(
        handle: handle,
        watchedRelativePaths: _folders.toList(growable: false),
      );
    } catch (_) {
      // The page is then renewed by hand.
    }
  }

  void _changed(List<String> paths) {
    // An empty path stands for changes that were too many to name.
    if (_closed || !paths.any((path) => path.isEmpty || _read.contains(path))) {
      return;
    }
    _timer?.cancel();
    _timer = Timer(settle, _onChanged);
  }

  Future<void> close() {
    _closed = true;
    _timer?.cancel();
    return _work = _work.then((_) async {
      await _events?.cancel();
      if (_handle case final handle?) {
        try {
          await _files.stopExplorerWatcher(handle: handle);
        } catch (_) {
          // It ends with the app.
        }
      }
    });
  }
}
