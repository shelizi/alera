import 'dart:async';

import 'package:alera/src/features/workbench/application/workspace_editor_file_watcher.dart';
import 'package:path/path.dart' as p;

/// Follows changes on disk of open files outside the project, with one watcher
/// for each of their folders. A folder is watched without what lies below it.
class ExternalEditorFileWatchers {
  ExternalEditorFileWatchers(this._create);

  final WorkspaceEditorFileWatcher Function() _create;
  final _byFolder = <String, WorkspaceEditorFileWatcher>{};
  bool _disposed = false;

  Future<void> update(Iterable<String> openPaths) async {
    if (_disposed) return;
    final namesByFolder = <String, Set<String>>{};
    for (final path in openPaths) {
      (namesByFolder[p.dirname(path)] ??= <String>{}).add(p.basename(path));
    }
    final retired = <WorkspaceEditorFileWatcher>[
      for (final folder in _byFolder.keys.toList(growable: false))
        if (!namesByFolder.containsKey(folder)) _byFolder.remove(folder)!,
    ];
    await Future.wait(<Future<void>>[
      for (final watcher in retired) _bestEffort(watcher.dispose()),
      for (final MapEntry(key: folder, value: names) in namesByFolder.entries)
        _bestEffort(
          (_byFolder[folder] ??= _create()).update(
            workspacePath: folder,
            openRelativePaths: names,
          ),
        ),
    ]);
  }

  Future<void> dispose() async {
    _disposed = true;
    final watchers = _byFolder.values.toList(growable: false);
    _byFolder.clear();
    await Future.wait(<Future<void>>[
      for (final watcher in watchers) _bestEffort(watcher.dispose()),
    ]);
  }

  /// The folder may be gone or on a disconnected drive. Saving still checks
  /// that the file did not change.
  Future<void> _bestEffort(Future<void> work) async {
    try {
      await work;
    } catch (_) {}
  }
}
